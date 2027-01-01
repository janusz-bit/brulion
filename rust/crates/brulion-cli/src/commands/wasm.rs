//! WebAssembly plugins (`brulion-cli wasm list | pack | check | run | toggle | inspect | docs | profile | toolset | seams | presets`):
//! manages special-folder WASM plugin notes (`Plugins/` / `Wtyczki/` / `Erweiterungen/`) and
//! built-in WASM plugins over `brulion-wasm-plugins` (`wasmi`).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::rc::Rc;

use brulion_app_shell::{
    AgentThread, DEVICE_STORE_PLUGIN_PROFILE_KEY, DevicePluginProfileState, DiscoveredPluginRecord,
    ParsedNotebookProfile, PluginManifestSeamDto, PluginManifestToolDto, PluginManifestToolsetDto,
    ProfileResolveContext, ResolvedPluginProfileDto, SessionPluginProfileState,
    approval_fingerprint_bytes, extract_plugins_block, is_valid_preset_id, merge_notebook_profiles,
    parse_notebook_profile_toml, parse_toolset_key, resolve_plugin_profile,
    serialize_notebook_profile_toml,
};
use brulion_extensions::builtin::{builtin_extension, builtin_for};
use brulion_extensions::notebookhost::NotebookHost;
use brulion_extensions::pageextension::{extension_id, permissions_from};
use brulion_extensions::{Host, Variant, VariantExt, VariantMap, vtext};
use brulion_markdown::is_encrypted_note_path;
use brulion_notebook::Notebook;
use brulion_qtjson::{Object, Value, parse as parse_json};
use brulion_text::fold_key;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::config::{CHATS_FOLDER, VAULT_PROFILE_PATH};
use brulion_vault::{ChangeSource, Vault};
use brulion_wasm_plugins::{
    MAX_WASM_BYTES, ManifestSeam, ManifestToolset, PackPluginOptions, WasmEngine, WasmLimits,
    WasmPayloadSource, WasmPlugin, builtin_wasm_plugin, builtin_wasm_plugins, check_wasm_plugin,
    check_wasm_plugin_page, compile_module, default_plugin_folder, inspect_wasm_compiled,
    is_wasm_plugin_folder, is_wasm_plugin_page, new_wasmi_engine, pack_wasm_plugin_note,
    read_wasm_plugin_page, wasm_plugin_hash,
};
use serde_json::Value as JsonValue;

use crate::commands::common::{
    extension_host_options, json_object_to_variant_map, variant_json, variant_map_json,
};
use crate::context::Call;
use crate::notes::trimmed;
use crate::output::unified_diff;
use crate::types::{
    CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_PARSE, EXIT_REFUSED,
    EXIT_USAGE,
};

/// `brulion-cli wasm list` — lists built-in WASM plugins and special-folder WASM plugin notes.
pub(crate) fn wasm_list(call: &mut Call<'_>) -> CommandResult {
    let nb = match call.nb() {
        Some(nb) => nb,
        None => return call.failed(),
    };

    let (enabled_cfg, disabled_cfg) = crate::commands::config::read_extension_toggles(nb.vault());
    let mut items: Vec<Value> = Vec::new();
    let mut lines: Vec<String> = Vec::new();

    for b in builtin_wasm_plugins() {
        let hash = wasm_plugin_hash(&b.plugin.bytes, &b.plugin.permissions);
        let enabled = !disabled_cfg.contains(&b.plugin.id);
        let mut o = Object::new();
        o.insert("id", b.plugin.id.as_str());
        o.insert("title", b.title_en);
        o.insert("builtin", true);
        o.insert("enabled", enabled);
        o.insert("bytes", b.plugin.bytes.len() as i64);
        o.insert(
            "permissions",
            b.plugin
                .permissions
                .iter()
                .map(|p| Value::from(p.as_str()))
                .collect::<Vec<_>>(),
        );
        o.insert("sha256", hash.as_str());
        lines.push(format!(
            "{} (built-in WASM, {}, {} B, sha256:{})",
            b.plugin.id,
            if enabled { "enabled" } else { "disabled" },
            b.plugin.bytes.len(),
            &hash[..12.min(hash.len())]
        ));
        items.push(Value::Object(o));
    }

    let (vault, index) = nb.vault_and_index();
    for shared in index.paths().iter() {
        let path = shared.as_ref();
        let Some(note) = index.note(path) else {
            continue;
        };
        let content_arc = index.content(path);
        let content = content_arc.as_deref().unwrap_or("");
        if !is_wasm_plugin_page(path, note, content) {
            continue;
        }
        let page = read_wasm_plugin_page(path, note, content);
        let enabled = !disabled_cfg.contains(&page.id) && enabled_cfg.contains(&page.id);
        let (byte_len, hash) = match &page.payload {
            WasmPayloadSource::Embedded { bytes, .. } => (bytes.len(), page.hash.clone()),
            WasmPayloadSource::CompanionFile(rel) => {
                let abs = format!("{}/{}", vault.root_path().trim_end_matches('/'), rel);
                match std::fs::read(&abs) {
                    Ok(bytes) => (bytes.len(), wasm_plugin_hash(&bytes, &page.permissions)),
                    Err(_) => (0, String::new()),
                }
            }
            WasmPayloadSource::Missing => (0, String::new()),
        };
        let mut o = Object::new();
        o.insert("id", page.id.as_str());
        o.insert("title", page.title.as_str());
        o.insert("path", page.path.as_str());
        o.insert("builtin", false);
        o.insert("enabled", enabled);
        o.insert("bytes", byte_len as i64);
        o.insert("description", page.description.as_str());
        o.insert(
            "permissions",
            page.permissions
                .iter()
                .map(|p| Value::from(p.as_str()))
                .collect::<Vec<_>>(),
        );
        o.insert("sha256", hash.as_str());
        o.insert(
            "problems",
            page.problems
                .iter()
                .map(|p| Value::from(p.as_str()))
                .collect::<Vec<_>>(),
        );
        lines.push(format!(
            "{} ({}, {}, {} B{})",
            page.id,
            page.path,
            if enabled { "enabled" } else { "disabled" },
            byte_len,
            if page.problems.is_empty() {
                String::new()
            } else {
                format!(", problems: {}", page.problems.join("; "))
            }
        ));
        items.push(Value::Object(o));
    }

    let mut out = Object::new();
    out.insert("runtime", WasmEngine::version().as_str());
    out.insert("plugins", items);
    call.ok(out, &lines.join("\n"))
}

/// `brulion-cli wasm pack <file>` — packs a compiled `.wasm` file into a Markdown plugin note
/// inside the notebook's special folder (`Plugins/` or `Wtyczki/`).
pub(crate) fn wasm_pack(call: &mut Call<'_>) -> CommandResult {
    let file_arg = trimmed(&call.str("file")).to_string();
    if file_arg.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "missing_file",
            &tr!("brulion::cli", "Specify a .wasm file to pack"),
            Object::new(),
        );
    }
    let wasm_bytes = match std::fs::read(&file_arg) {
        Ok(b) => b,
        Err(e) => {
            return call.fail(
                EXIT_NOT_FOUND,
                "read_failed",
                &tr!(
                    "brulion::cli",
                    "Could not read %1: %2",
                    file_arg,
                    e.to_string()
                ),
                Object::new(),
            );
        }
    };

    let stem = Path::new(&file_arg)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("plugin");
    let title = {
        let raw_title = call.str("title");
        let t = trimmed(&raw_title);
        if t.is_empty() {
            stem.to_string()
        } else {
            t.to_string()
        }
    };
    let description = trimmed(&call.str("description")).to_string();
    let overrides = trimmed(&call.str("overrides")).to_string();
    let raw_mode = call.flag("raw");
    let link_mode = call.flag("link");
    let perms_raw = trimmed(&call.str("permissions")).to_string();
    let perms_words: Vec<String> = perms_raw
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let mut bad_perms = Vec::new();
    let permissions = permissions_from(&perms_words, Some(&mut bad_perms));
    if !bad_perms.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "unknown_permission",
            &tr!(
                "brulion::cli",
                "Unknown permissions: %1",
                bad_perms.join(", ")
            ),
            Object::new(),
        );
    }

    let ui_lang = call.ctx.language();
    let folder = default_plugin_folder(&ui_lang);
    let out_arg = trimmed(&call.str("out")).to_string();
    let note_path = if out_arg.is_empty() {
        format!("{folder}/{title}.md")
    } else {
        let norm = paths::normalize(&out_arg);
        if norm.ends_with(".md") {
            norm
        } else {
            format!("{norm}.md")
        }
    };
    if !is_wasm_plugin_folder(&note_path) {
        return call.fail(
            EXIT_USAGE,
            "invalid_folder",
            &tr!(
                "brulion::cli",
                "WASM plugin notes must be written inside %1/ (or Plugins/ / Wtyczki/): %2",
                folder,
                note_path
            ),
            Object::new(),
        );
    }

    let companion_name = if link_mode {
        Some(format!("{}.wasm", extension_id(&title)))
    } else {
        None
    };

    let note_text = match pack_wasm_plugin_note(
        &wasm_bytes,
        &PackPluginOptions {
            title: title.clone(),
            description,
            permissions: permissions.clone(),
            overrides,
            gzip: !raw_mode,
            companion_file: companion_name.clone(),
            ui_lang: ui_lang.clone(),
        },
    ) {
        Ok(md) => md,
        Err(err) => {
            return call.fail(EXIT_PARSE, "invalid_wasm", &err, Object::new());
        }
    };

    let hash = wasm_plugin_hash(&wasm_bytes, &permissions);
    let dry_run = call.ctx.globals.dry_run;
    let nb = match call.nb() {
        Some(nb) => nb,
        None => return call.failed(),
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
            if let Err(e) = std::fs::write(&abs, &wasm_bytes) {
                return call.fail(EXIT_INTERNAL, "write_failed", &e.to_string(), Object::new());
            }
        }
        let (vault, _) = nb.vault_and_index();
        let ok = vault.write_text(&note_path, &note_text, ChangeSource::External);
        if !ok {
            return call.fail(
                EXIT_INTERNAL,
                "write_failed",
                &tr!("brulion::cli", "Could not write %1", note_path),
                Object::new(),
            );
        }
    }

    let mut out = Object::new();
    out.insert("path", note_path.as_str());
    out.insert("id", extension_id(&title).as_str());
    out.insert("bytes", wasm_bytes.len() as i64);
    out.insert("sha256", hash.as_str());
    out.insert("dryRun", dry_run);
    if let Some(comp) = &companion_name {
        out.insert("companion", comp.as_str());
    }
    let summary = format!(
        "Packed {} ({} B) -> {} (sha256:{})",
        file_arg,
        wasm_bytes.len(),
        note_path,
        &hash[..12.min(hash.len())]
    );
    call.ok(out, &summary)
}

struct ResolvedWasm {
    plugin: WasmPlugin,
    page: Option<(String, String)>,
}

/// Resolves a WASM plugin by built-in id, plugin id, title, or vault path.
fn resolve_wasm_plugin(
    call: &mut Call<'_>,
    name: &str,
) -> Result<ResolvedWasm, Box<CommandResult>> {
    let wanted = trimmed(name);
    let wanted_norm = paths::normalize(wanted);
    let wanted_fold = fold_key(wanted);
    let wanted_id = extension_id(wanted);

    let nb = match call.nb() {
        Some(nb) => nb,
        None => return Err(Box::new(call.failed())),
    };

    // 1. Check special-folder plugin notes first (allows built-in overrides).
    let mut found_page = None;
    {
        let idx = nb.index();
        for shared in idx.paths().iter() {
            let path = shared.as_ref();
            let Some(note) = idx.note(path) else {
                continue;
            };
            let content_arc = idx.content(path);
            let content = content_arc.as_deref().unwrap_or("");
            if !is_wasm_plugin_page(path, note, content) {
                continue;
            }
            let page = read_wasm_plugin_page(path, note, content);
            if path.eq_ignore_ascii_case(&wanted_norm)
                || page.id == wanted_id
                || fold_key(&page.title) == wanted_fold
                || (!page.overrides.is_empty() && page.overrides == wanted_id)
            {
                found_page = Some((path.to_string(), content.to_string(), page));
                break;
            }
        }
    }

    if let Some((path, content, page)) = found_page {
        let builtin = builtin_for(if page.overrides.is_empty() {
            &page.id
        } else {
            &page.overrides
        });
        let bytes = match &page.payload {
            WasmPayloadSource::Embedded { bytes, .. } => bytes.clone(),
            WasmPayloadSource::CompanionFile(rel) => {
                let (vault, _) = nb.vault_and_index();
                vault.read_binary(rel).ok_or_else(|| {
                    Box::new(call.fail(
                        EXIT_NOT_FOUND,
                        "missing_wasm",
                        &tr!("brulion::cli", "Companion WASM file not found: %1", rel),
                        Object::new(),
                    ))
                })?
            }
            WasmPayloadSource::Missing => {
                let msg = page
                    .problems
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "missing WASM payload".into());
                return Err(Box::new(call.fail(
                    EXIT_PARSE,
                    "invalid_wasm_page",
                    &msg,
                    Object::new(),
                )));
            }
        };
        let mut plugin = WasmPlugin::new(
            if builtin.is_empty() {
                page.id.clone()
            } else {
                builtin.clone()
            },
            bytes,
        )
        .named(page.title.clone())
        .permissions(page.permissions.clone());
        if !builtin.is_empty() {
            plugin.data = builtin_extension(&builtin).data;
        }
        return Ok(ResolvedWasm {
            plugin,
            page: Some((path, content)),
        });
    }

    // 2. Check built-in WASM plugins.
    let builtin_id = builtin_for(&wanted_id);
    let key = if builtin_id.is_empty() {
        wanted_id.as_str()
    } else {
        builtin_id.as_str()
    };
    if let Some(plugin) = builtin_wasm_plugin(key) {
        return Ok(ResolvedWasm { plugin, page: None });
    }

    Err(Box::new(call.fail(
        EXIT_NOT_FOUND,
        "plugin_not_found",
        &tr!("brulion::cli", "No WASM plugin named \"%1\"", wanted),
        Object::new(),
    )))
}

/// `brulion-cli wasm check <name>` — loads a WASM plugin in a dry-run sandbox.
pub(crate) fn wasm_check(call: &mut Call<'_>) -> CommandResult {
    let name = call.str("name");
    let ResolvedWasm {
        plugin,
        page: page_info,
    } = match resolve_wasm_plugin(call, &name) {
        Ok(found) => found,
        Err(res) => return *res,
    };
    let options = extension_host_options(call);
    let nb = match call.nb() {
        Some(nb) => nb,
        None => return call.failed(),
    };
    let report = nb.with_shared_parts(|vault, index| {
        if let Some((path, content)) = page_info {
            check_wasm_plugin_page(
                vault,
                index,
                &path,
                &content,
                &options,
                WasmLimits::default(),
            )
        } else {
            check_wasm_plugin(vault, index, &plugin, &options, WasmLimits::default())
        }
    });
    let ok = report.get("ok").is_some_and(VariantExt::to_bool);
    let obj = variant_map_json(&report);
    if ok {
        let cmds = report
            .get("commands")
            .map(VariantExt::to_list)
            .map_or(0, |v| v.len());
        let views = report
            .get("views")
            .map(VariantExt::to_list)
            .map_or(0, |v| v.len());
        call.ok(
            obj,
            &format!("OK: {} ({cmds} command(s), {views} view(s))", plugin.id),
        )
    } else {
        let err = report
            .get("error")
            .map(Variant::to_qstring)
            .unwrap_or_else(|| "WASM plugin failed to load".into());
        call.fail(EXIT_PARSE, "wasm_check_failed", &err, obj)
    }
}

/// `brulion-cli wasm run <name> [command]` — runs a WASM plugin command, view, or view action
/// over a dry-run sandbox host and prints the result and any computed diffs.
pub(crate) fn wasm_run(call: &mut Call<'_>) -> CommandResult {
    let name = call.str("name");
    let command = trimmed(&call.str("command")).to_string();
    let view = trimmed(&call.str("view")).to_string();
    let action = trimmed(&call.str("action")).to_string();
    let raw_args = trimmed(&call.str("args")).to_string();

    if command.is_empty() && view.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "missing_target",
            &tr!("brulion::cli", "Specify a command name or --view"),
            Object::new(),
        );
    }

    let arg_map = if raw_args.is_empty() {
        VariantMap::new()
    } else {
        match parse_json(raw_args.as_bytes()) {
            Ok(Value::Object(obj)) => json_object_to_variant_map(&obj),
            _ => {
                return call.fail(
                    EXIT_USAGE,
                    "invalid_args",
                    &tr!("brulion::cli", "--args must be a JSON object"),
                    Object::new(),
                );
            }
        }
    };

    let ResolvedWasm { plugin, .. } = match resolve_wasm_plugin(call, &name) {
        Ok(found) => found,
        Err(res) => return *res,
    };
    let options = extension_host_options(call);
    let nb = match call.nb() {
        Some(nb) => nb,
        None => return call.failed(),
    };

    let outcome = nb.with_shared_parts(|vault, index| {
        let printed: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let host = Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
        {
            let printed = Rc::clone(&printed);
            host.borrow_mut().on_log = Some(Box::new(move |_, text| {
                printed.borrow_mut().push(text.to_string());
            }));
        }
        let engine = WasmEngine::new();
        if let Err(err) = engine.start(
            Rc::clone(&host) as Rc<RefCell<dyn Host>>,
            WasmLimits::default(),
        ) {
            return Err((EXIT_INTERNAL, "engine_unavailable", err));
        }
        let loaded = engine.load(&plugin);
        if !loaded.ok() {
            return Err((EXIT_PARSE, "load_failed", loaded.error));
        }
        let result = if !view.is_empty() && !action.is_empty() {
            engine.act(&plugin.id, &view, &action, &arg_map)
        } else if !view.is_empty() {
            engine.render(&plugin.id, &view, &arg_map)
        } else {
            let mut ctx = VariantMap::new();
            ctx.insert("page".into(), vtext(""));
            ctx.insert("selection".into(), vtext(""));
            ctx.insert("args".into(), Variant::Map(arg_map));
            engine.run_command(&plugin.id, &command, &ctx)
        };
        let writes = host.borrow().dry_writes().to_vec();
        let logs = printed.borrow().clone();
        Ok((result, writes, logs))
    });

    let (result, writes, logs) = match outcome {
        Ok(v) => v,
        Err((code, id, msg)) => return call.fail(code, id, &msg, Object::new()),
    };

    let mut out = Object::new();
    out.insert("ok", result.ok());
    out.insert("status", result.status.name());
    out.insert("value", variant_json(&result.value));
    out.insert(
        "printed",
        logs.iter()
            .map(|s| Value::from(s.as_str()))
            .collect::<Vec<_>>(),
    );
    let write_items: Vec<Value> = writes
        .iter()
        .map(|w| {
            let mut o = Object::new();
            o.insert("path", w.path.as_str());
            o.insert("created", !w.existed);
            o.insert(
                "diff",
                unified_diff(&w.before, &w.after, &w.path, &w.path).as_str(),
            );
            Value::Object(o)
        })
        .collect();
    if !write_items.is_empty() {
        out.insert("writes", write_items);
    }

    if result.ok() {
        let text = match &result.value {
            Variant::String(s) => s.clone(),
            Variant::Null => String::new(),
            other => {
                brulion_qtjson::to_json(&variant_json(other), brulion_qtjson::JsonFormat::Indented)
            }
        };
        call.ok(out, &text)
    } else {
        call.fail(EXIT_PARSE, "wasm_run_failed", &result.error, out)
    }
}

/// `brulion-cli wasm toggle <id> --enable|--disable` — enables or disables a built-in WASM plugin
/// or special-folder WASM plugin note in `.brulion/config.json`.
pub(crate) fn wasm_toggle(call: &mut Call<'_>) -> CommandResult {
    let raw_id = trimmed(&call.str("id")).to_owned();
    let enable = call.flag("enable");
    let disable = call.flag("disable");
    if enable == disable {
        return call.fail(
            EXIT_USAGE,
            "invalid_arguments",
            &tr!(
                "brulion::cli",
                "Specify exactly one of --enable or --disable"
            ),
            Object::new(),
        );
    }
    if raw_id.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "name_required",
            &tr!("brulion::cli", "Which WASM plugin? (wasm list shows them)"),
            Object::new(),
        );
    }
    let canonical = crate::commands::config::canonical_builtin_alias(&raw_id).to_owned();
    let ResolvedWasm { plugin, page } = match resolve_wasm_plugin(call, &canonical) {
        Ok(found) => found,
        Err(res) => return *res,
    };
    let is_builtin = page.is_none();
    crate::commands::config::apply_extension_toggle(call, &plugin.id, enable, is_builtin)
}

/// `brulion-cli wasm inspect [--app]` — inspects the WASM Plugin Kernel runtime, active
/// generations, ABI versions, declared capabilities, dependencies, and reversible effect graph.
pub(crate) fn wasm_inspect(call: &mut Call<'_>) -> CommandResult {
    if call.flag("app") {
        return crate::commands::app::app_result(call, "runtimeInspect", &Object::new(), 20_000);
    }
    let mut options = extension_host_options(call);
    options.dry_run = true;
    let nb = match call.nb() {
        Some(nb) => nb,
        None => return call.failed(),
    };
    let (enabled_cfg, disabled_cfg) = crate::commands::config::read_extension_toggles(nb.vault());
    let vault_root = nb.vault().root_path().to_owned();

    let snap = match nb.with_shared_parts(|vault, index| {
        let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(NotebookHost::new(
            vault,
            Rc::clone(&index),
            options,
        )));
        let engine = WasmEngine::new();
        engine.start(host, WasmLimits::default())?;

        for b in builtin_wasm_plugins() {
            if !disabled_cfg.contains(&b.plugin.id) {
                let mut plugin = b.plugin;
                plugin.name = b.title_en.to_owned();
                let _ = engine.load(&plugin);
            }
        }

        let candidates: Vec<(String, String, Vec<String>, Vec<u8>)> = {
            let idx = index.borrow();
            let mut out = Vec::new();
            for shared in idx.paths().iter() {
                let path = shared.as_ref();
                let Some(note) = idx.note(path) else {
                    continue;
                };
                let content_arc = idx.content(path);
                let content = content_arc.as_deref().unwrap_or("");
                if !is_wasm_plugin_page(path, note, content) {
                    continue;
                }
                let page = read_wasm_plugin_page(path, note, content);
                let enabled = !disabled_cfg.contains(&page.id) && enabled_cfg.contains(&page.id);
                if enabled {
                    let maybe_bytes = match &page.payload {
                        WasmPayloadSource::Embedded { bytes, .. } => Some(bytes.clone()),
                        WasmPayloadSource::CompanionFile(rel) => {
                            let abs = format!("{}/{}", vault_root.trim_end_matches('/'), rel);
                            std::fs::read(&abs).ok()
                        }
                        WasmPayloadSource::Missing => None,
                    };
                    if let Some(bytes) = maybe_bytes {
                        out.push((page.id, page.title, page.permissions, bytes));
                    }
                }
            }
            out
        };
        for (id, title, permissions, bytes) in candidates {
            let plugin = WasmPlugin::new(id, bytes)
                .named(title)
                .permissions(permissions);
            let _ = engine.load(&plugin);
        }

        Ok::<_, String>(engine.inspect_runtime())
    }) {
        Ok(s) => s,
        Err(err) => return call.fail(EXIT_INTERNAL, "wasm_start_failed", &err, Object::new()),
    };

    let effect_kind_str = |k: brulion_wasm_plugins::PluginEffectKind| -> &'static str {
        use brulion_wasm_plugins::PluginEffectKind;
        match k {
            PluginEffectKind::Command => "command",
            PluginEffectKind::View => "view",
            PluginEffectKind::Contribution => "contribution",
            PluginEffectKind::Decorator => "decorator",
            PluginEffectKind::ReplaceView => "replaceView",
            PluginEffectKind::InputRule => "inputRule",
            PluginEffectKind::TagStyle => "tagStyle",
            PluginEffectKind::Theme => "theme",
            PluginEffectKind::Hook => "hook",
            PluginEffectKind::Middleware => "middleware",
            PluginEffectKind::Macro => "macro",
            PluginEffectKind::Variable => "variable",
            PluginEffectKind::Toolset => "toolset",
            PluginEffectKind::Seam => "seam",
            PluginEffectKind::Timer => "timer",
        }
    };
    let str_list = |items: &[String]| -> Value {
        items
            .iter()
            .map(|s| Value::from(s.as_str()))
            .collect::<Vec<_>>()
            .into()
    };
    let mut parsed = Object::new();
    parsed.insert("runtime", snap.runtime.as_str());
    parsed.insert(
        "abiSupported",
        snap.abi_supported
            .iter()
            .map(|v| Value::from(i64::from(*v)))
            .collect::<Vec<_>>(),
    );
    let plugins_arr: Vec<Value> = snap
        .plugins
        .iter()
        .map(|p| {
            let mut po = Object::new();
            po.insert("id", p.id.as_str());
            po.insert("name", p.name.as_str());
            po.insert("version", p.version.as_str());
            po.insert("generation", p.generation as i64);
            po.insert("abiVersion", i64::from(p.abi_version));
            po.insert("ephemeral", p.ephemeral);
            po.insert("sourceLang", p.source_lang.as_str());
            po.insert("declaredCaps", str_list(&p.declared_caps));
            po.insert("permissions", str_list(&p.permissions));
            po.insert("requires", str_list(&p.requires));
            po.insert("missingRequires", str_list(&p.missing_requires));
            po.insert("status", p.status.as_str());
            if let Some(err) = &p.error {
                po.insert("error", err.as_str());
            }
            let effs: Vec<Value> = p
                .effects
                .iter()
                .map(|e| {
                    let mut eo = Object::new();
                    eo.insert("pluginId", e.plugin_id.as_str());
                    eo.insert("generation", e.generation as i64);
                    eo.insert("kind", effect_kind_str(e.kind));
                    eo.insert("key", e.key.as_str());
                    Value::Object(eo)
                })
                .collect();
            po.insert("effects", effs);
            po.insert("docsTopics", str_list(&p.docs_topics));
            po.insert("toolsetIds", str_list(&p.toolset_ids));
            po.insert("seamKeys", str_list(&p.seam_keys));
            po.insert("middleware", str_list(&p.middleware));
            Value::Object(po)
        })
        .collect();
    parsed.insert("plugins", plugins_arr);
    let mut lines = vec![format!(
        "Runtime: {} (ABI {:?}, {} active plugins)",
        snap.runtime,
        snap.abi_supported,
        snap.plugins.len()
    )];
    for p in &snap.plugins {
        lines.push(format!(
            "  {} (gen {}, ABI v{}, {}, {} effects{})",
            p.id,
            p.generation,
            p.abi_version,
            p.status,
            p.effects.len(),
            if p.missing_requires.is_empty() {
                String::new()
            } else {
                format!(", missing: {}", p.missing_requires.join(","))
            }
        ));
    }
    call.ok(parsed, &lines.join("\n"))
}

/// `brulion-cli wasm docs [--plugin <id>] [--topic <name>] [--outline] [--section <heading>] [--app]`
/// — lists or reads embedded Markdown plugin documentation (`README` and `docs/<topic>.md`).
pub(crate) fn wasm_docs(call: &mut Call<'_>) -> CommandResult {
    let plugin_id = trimmed(&call.str("plugin")).to_owned();
    let topic = trimmed(&call.str("topic")).to_owned();
    let section = trimmed(&call.str("section")).to_owned();
    let outline = call.flag("outline");

    if call.flag("app") {
        if plugin_id.is_empty() {
            return crate::commands::app::app_result(
                call,
                "pluginDocsList",
                &Object::new(),
                20_000,
            );
        }
        let mut params = Object::new();
        params.insert("id", plugin_id);
        if !topic.is_empty() {
            params.insert("topic", topic);
        }
        if outline {
            params.insert("outline", true);
        }
        if !section.is_empty() {
            params.insert("section", section);
        }
        return crate::commands::app::app_result(call, "pluginDocsRead", &params, 20_000);
    }

    let mut options = extension_host_options(call);
    options.dry_run = true;
    let nb = match call.nb() {
        Some(nb) => nb,
        None => return call.failed(),
    };
    let vault_root = nb.vault().root_path().to_owned();
    let topic_opt = (!topic.is_empty()).then_some(topic.as_str());
    let section_opt = (!section.is_empty()).then_some(section.as_str());

    let loaded = nb.with_shared_parts(|vault, index| {
        let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(NotebookHost::new(
            vault,
            Rc::clone(&index),
            options,
        )));
        let engine = WasmEngine::new();
        engine.start(host, WasmLimits::default())?;
        for b in builtin_wasm_plugins() {
            let mut plugin = b.plugin;
            plugin.name = b.title_en.to_owned();
            let _ = engine.load(&plugin);
        }
        let candidates: Vec<(String, String, Vec<u8>)> = {
            let idx = index.borrow();
            let mut out = Vec::new();
            for shared in idx.paths().iter() {
                let path = shared.as_ref();
                let Some(note) = idx.note(path) else {
                    continue;
                };
                let content_arc = idx.content(path);
                let content = content_arc.as_deref().unwrap_or("");
                if !is_wasm_plugin_page(path, note, content) {
                    continue;
                }
                let page = read_wasm_plugin_page(path, note, content);
                let maybe_bytes = match &page.payload {
                    WasmPayloadSource::Embedded { bytes, .. } => Some(bytes.clone()),
                    WasmPayloadSource::CompanionFile(rel) => {
                        let abs = format!("{}/{}", vault_root.trim_end_matches('/'), rel);
                        std::fs::read(&abs).ok()
                    }
                    WasmPayloadSource::Missing => None,
                };
                if let Some(bytes) = maybe_bytes {
                    out.push((page.id, page.title, bytes));
                }
            }
            out
        };
        for (id, title, bytes) in candidates {
            // Reading docs must grant zero permissions to vault plugins.
            let plugin = WasmPlugin::new(id, bytes)
                .named(title)
                .permissions(Vec::<String>::new());
            let _ = engine.load(&plugin);
        }
        if plugin_id.is_empty() {
            Ok::<_, String>((Some(engine.list_docs()), None))
        } else {
            Ok((
                None,
                Some(engine.read_doc(&plugin_id, topic_opt, outline, section_opt)),
            ))
        }
    });

    let (maybe_list, maybe_doc) = match loaded {
        Ok(pair) => pair,
        Err(err) => return call.fail(EXIT_INTERNAL, "wasm_start_failed", &err, Object::new()),
    };

    if let Some(list) = maybe_list {
        let mut parsed = Object::new();
        let plugins_arr: Vec<Value> = list
            .iter()
            .map(|d| {
                let mut o = Object::new();
                o.insert("id", d.id.as_str());
                o.insert("name", d.name.as_str());
                o.insert("description", d.description.as_str());
                o.insert("hasReadme", d.has_readme);
                o.insert(
                    "topics",
                    d.topics
                        .iter()
                        .map(|t| Value::from(t.as_str()))
                        .collect::<Vec<_>>(),
                );
                Value::Object(o)
            })
            .collect();
        parsed.insert("plugins", plugins_arr);
        let lines: Vec<String> = list
            .iter()
            .map(|d| {
                if d.topics.is_empty() {
                    format!("{} — {}", d.id, d.name)
                } else {
                    format!("{} — {} [topics: {}]", d.id, d.name, d.topics.join(", "))
                }
            })
            .collect();
        return call.ok(parsed, &lines.join("\n"));
    }

    match maybe_doc.unwrap_or_else(|| Err("doc_not_found".to_owned())) {
        Ok(doc) => {
            let mut parsed = Object::new();
            parsed.insert("id", doc.id.as_str());
            parsed.insert("topic", doc.topic.as_str());
            parsed.insert("title", doc.title.as_str());
            parsed.insert("content", doc.content.as_str());
            let outline_arr: Vec<Value> = doc
                .outline
                .iter()
                .map(|h| {
                    let mut ho = Object::new();
                    ho.insert("level", i64::from(h.level));
                    ho.insert("title", h.title.as_str());
                    ho.insert("line", h.line as i64);
                    Value::Object(ho)
                })
                .collect();
            parsed.insert("outline", outline_arr);
            let text = if outline {
                doc.outline
                    .iter()
                    .map(|h| {
                        format!(
                            "{} {} (line {})",
                            "#".repeat(h.level as usize),
                            h.title,
                            h.line
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                doc.content
            };
            call.ok(parsed, &text)
        }
        Err(err) => call.fail(EXIT_NOT_FOUND, "doc_not_found", &err, Object::new()),
    }
}

// ---- Stage 4: Layered Profiles, switchedTools, Capability Seams & Agent Presets -----------------

const MAX_APPROVALS_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_CHAT_THREAD_BYTES: u64 = 8 * 1024 * 1024;

/// Converts a `serde_json::Value` into `brulion_qtjson::Value`.
pub(crate) fn serde_to_qt(val: &JsonValue) -> Value {
    match val {
        JsonValue::Null => Value::Null,
        JsonValue::Bool(b) => Value::Bool(*b),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Integer(i)
            } else if let Some(u) = n.as_u64() {
                if let Ok(i) = i64::try_from(u) {
                    Value::Integer(i)
                } else {
                    Value::Double(u as f64)
                }
            } else if let Some(f) = n.as_f64() {
                Value::Double(f)
            } else {
                Value::Null
            }
        }
        JsonValue::String(s) => Value::from(s.as_str()),
        JsonValue::Array(items) => Value::Array(items.iter().map(serde_to_qt).collect()),
        JsonValue::Object(map) => {
            let mut obj = Object::new();
            for (k, v) in map {
                obj.insert(k.as_str(), serde_to_qt(v));
            }
            Value::Object(obj)
        }
    }
}

/// Converts a `serde_json::Value` into a `brulion_qtjson::Object` (empty if not an object).
pub(crate) fn serde_to_qt_object(val: &JsonValue) -> Object {
    match serde_to_qt(val) {
        Value::Object(obj) => obj,
        _ => Object::new(),
    }
}

/// Converts a `brulion_qtjson::Value` into `serde_json::Value`.
pub(crate) fn qt_to_serde(val: &Value) -> JsonValue {
    match val {
        Value::Null | Value::Undefined => JsonValue::Null,
        Value::Bool(b) => JsonValue::Bool(*b),
        Value::Integer(i) => JsonValue::Number((*i).into()),
        Value::Double(d) => serde_json::Number::from_f64(*d)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        Value::String(s) => JsonValue::String(s.as_str().to_owned()),
        Value::Array(items) => JsonValue::Array(items.iter().map(qt_to_serde).collect()),
        Value::Object(obj) => {
            let mut map = serde_json::Map::new();
            for (k, v) in obj.iter() {
                map.insert(k.as_str().to_owned(), qt_to_serde(v));
            }
            JsonValue::Object(map)
        }
    }
}

/// Sanitizes a plugin ID or tool name into a deterministic ASCII MCP identifier segment
/// (`[a-z0-9_]+`).
pub(crate) fn sanitize_mcp_ident(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_underscore = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    let trimmed_out = out.trim_matches('_').to_owned();
    if trimmed_out.is_empty() {
        "item".to_owned()
    } else {
        trimmed_out
    }
}

/// Canonical MCP tool name for a plugin tool: `brulion_plugin_<sanitized_plugin>_<sanitized_tool>`.
pub(crate) fn plugin_mcp_tool_name(plugin_id: &str, tool_name: &str) -> String {
    format!(
        "brulion_plugin_{}_{}",
        sanitize_mcp_ident(plugin_id),
        sanitize_mcp_ident(tool_name)
    )
}

/// One discovered built-in or vault WASM plugin along with its verified binary (present ONLY when
/// `built_in || approved` so unapproved vault code can never be executed).
pub(crate) struct DiscoveredCliPlugin {
    pub record: DiscoveredPluginRecord,
    pub short_id: String,
    pub plugin: Option<WasmPlugin>,
}

/// Bounded file reader preventing oversized reads on untrusted vault metadata.
fn read_bounded_file(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(limit + 1).read_to_end(&mut buf).ok()?;
    if (buf.len() as u64) > limit {
        return None;
    }
    Some(buf)
}

/// Reads device-local `.brulion/ext-approvals.json` returning `key -> sha256_hash`.
fn read_approved_hashes(vault_root: &str) -> HashMap<String, String> {
    let path = Path::new(vault_root).join(".brulion/ext-approvals.json");
    let Some(bytes) = read_bounded_file(&path, MAX_APPROVALS_FILE_BYTES) else {
        return HashMap::new();
    };
    let Ok(JsonValue::Object(root)) = serde_json::from_slice::<JsonValue>(&bytes) else {
        return HashMap::new();
    };
    let Some(JsonValue::Object(approvals)) = root.get("approvals") else {
        return HashMap::new();
    };
    let mut out = HashMap::with_capacity(approvals.len());
    for (k, v) in approvals {
        if let Some(hash) = v.get("hash").and_then(JsonValue::as_str) {
            out.insert(k.clone(), hash.to_owned());
        }
    }
    out
}

fn manifest_toolsets_to_dto(toolsets: &[ManifestToolset]) -> Vec<PluginManifestToolsetDto> {
    toolsets
        .iter()
        .map(|ts| PluginManifestToolsetDto {
            id: ts.id.clone(),
            label: ts.label.clone(),
            default_enabled: ts.default_enabled,
            tools: ts
                .tools
                .iter()
                .map(|t| PluginManifestToolDto {
                    name: t.name.clone(),
                    description: t.description.clone(),
                    input_schema: t.input_schema.clone(),
                    mutates: t.mutates,
                })
                .collect(),
        })
        .collect()
}

fn manifest_seams_to_dto(seams: &[ManifestSeam]) -> Vec<PluginManifestSeamDto> {
    seams
        .iter()
        .map(|s| PluginManifestSeamDto {
            seam: s.seam.clone(),
            key: s.key.clone(),
            label: s.label.clone(),
        })
        .collect()
}

/// Discovers all built-in WASM plugins and special-folder WASM plugin notes in `nb`.
///
/// Security invariant: unapproved vault WASM plugins are NEVER compiled or executed and always
/// return `approved = false` with `plugin = None`.
pub(crate) fn discover_cli_plugins(nb: &mut Notebook, language: &str) -> Vec<DiscoveredCliPlugin> {
    let vault_root = nb.vault().root_path().to_owned();
    let approved_hashes = read_approved_hashes(&vault_root);
    let wasmi_engine = new_wasmi_engine();
    let mut out: Vec<DiscoveredCliPlugin> = Vec::new();

    // 1. Built-in compiled WASM plugins.
    for b in builtin_wasm_plugins() {
        let mut plugin = b.plugin;
        plugin.name = b.title_en.to_owned();
        let mut rec = DiscoveredPluginRecord {
            id: plugin.id.clone(),
            name: plugin.name.clone(),
            built_in: true,
            approved: true,
            ephemeral: false,
            default_enabled: true,
            generation: 1,
            toolsets: Vec::new(),
            seams: Vec::new(),
            middleware: Vec::new(),
            middleware_priority: 0,
        };
        if let Ok(module) = compile_module(&wasmi_engine, &plugin.id, &plugin.bytes)
            && let Ok(summary) = inspect_wasm_compiled(
                &wasmi_engine,
                &plugin.id,
                &plugin.name,
                &plugin.permissions,
                module,
                language,
            )
        {
            rec.toolsets = manifest_toolsets_to_dto(&summary.toolsets);
            rec.seams = manifest_seams_to_dto(&summary.seams);
            rec.middleware = summary.middleware;
            rec.middleware_priority = summary.middleware_priority;
        }
        let short_id = plugin.id.clone();
        out.push(DiscoveredCliPlugin {
            record: rec,
            short_id,
            plugin: Some(plugin),
        });
    }

    // 2. Special-folder vault WASM plugin notes (`Plugins/`, `Wtyczki/`, `Erweiterungen/`).
    let raw_notes: Vec<(String, String, brulion_wasm_plugins::WasmPluginPage)> = {
        let (_, idx) = nb.vault_and_index();
        let mut found = Vec::new();
        for shared in idx.paths().iter() {
            let path = shared.as_ref();
            let Some(note) = idx.note(path) else {
                continue;
            };
            let content_arc = idx.content(path);
            let content = content_arc.as_deref().unwrap_or("");
            if !is_wasm_plugin_page(path, note, content) {
                continue;
            }
            let page = read_wasm_plugin_page(path, note, content);
            found.push((path.to_owned(), content.to_owned(), page));
        }
        found
    };

    for (rel_path, content, page) in raw_notes {
        let canonical_id = format!("wasm:{rel_path}");
        let companion_bytes = match &page.payload {
            WasmPayloadSource::CompanionFile(rel) => {
                let full = Path::new(&vault_root).join(rel);
                match read_bounded_file(&full, MAX_WASM_BYTES as u64) {
                    Some(bytes) if page.verify_bytes(&bytes).is_ok() => Some(bytes),
                    _ => None,
                }
            }
            _ => None,
        };
        let has_companion = matches!(page.payload, WasmPayloadSource::CompanionFile(_));
        let current_hash = approval_fingerprint_bytes(&content, companion_bytes.as_deref());
        let candidates = [
            rel_path.as_str(),
            canonical_id.as_str(),
            &format!("page:{rel_path}"),
            &format!("file:{rel_path}"),
        ];
        let hash_approved = (!has_companion || companion_bytes.is_some())
            && candidates
                .iter()
                .any(|k| approved_hashes.get(*k).is_some_and(|h| h == &current_hash));

        let mut rec = DiscoveredPluginRecord {
            id: canonical_id.clone(),
            name: page.title.clone(),
            built_in: false,
            approved: false,
            ephemeral: false,
            default_enabled: false,
            generation: 0,
            toolsets: Vec::new(),
            seams: Vec::new(),
            middleware: Vec::new(),
            middleware_priority: 0,
        };
        let mut verified_plugin = None;

        if hash_approved {
            let maybe_bytes = match &page.payload {
                WasmPayloadSource::Embedded { bytes, .. } => {
                    if page.verify_bytes(bytes).is_ok() {
                        Some(bytes.clone())
                    } else {
                        None
                    }
                }
                WasmPayloadSource::CompanionFile(_) => companion_bytes,
                WasmPayloadSource::Missing => None,
            };
            if let Some(bytes) = maybe_bytes {
                rec.approved = true;
                rec.generation = 1;
                if let Ok(module) = compile_module(&wasmi_engine, &canonical_id, &bytes)
                    && let Ok(summary) = inspect_wasm_compiled(
                        &wasmi_engine,
                        &canonical_id,
                        &page.title,
                        &page.permissions,
                        module,
                        language,
                    )
                {
                    rec.toolsets = manifest_toolsets_to_dto(&summary.toolsets);
                    rec.seams = manifest_seams_to_dto(&summary.seams);
                    rec.middleware = summary.middleware;
                    rec.middleware_priority = summary.middleware_priority;
                }
                verified_plugin = Some(
                    WasmPlugin::new(canonical_id, bytes)
                        .named(page.title.clone())
                        .permissions(page.permissions.clone()),
                );
            }
        }

        out.push(DiscoveredCliPlugin {
            record: rec,
            short_id: page.id,
            plugin: verified_plugin,
        });
    }

    out
}

/// Reads Layer 2 notebook plugin profile (`.brulion/profile.toml` overlaid by first
/// ```` ```brulion-plugins ```` / `~~~brulion-plugins` block in the settings note).
pub(crate) fn read_notebook_profile(vault: &mut Vault) -> ParsedNotebookProfile {
    let file_profile = vault
        .read_text(VAULT_PROFILE_PATH)
        .map(|raw| parse_notebook_profile_toml(&raw, VAULT_PROFILE_PATH));
    let note_text = vault.settings_note_text().to_owned();
    let block = extract_plugins_block(&note_text);
    let note_profile = (!block.trim().is_empty()).then(|| {
        let raw_label = vault.settings_note();
        let label = if raw_label.is_empty() {
            "Notebook settings.md"
        } else {
            raw_label
        };
        parse_notebook_profile_toml(&block, &format!("{label} ```brulion-plugins"))
    });
    merge_notebook_profiles(file_profile, note_profile)
}

/// Loads device-local Layer 3 plugin profile overrides from the notebook's device store.
pub(crate) fn load_device_plugin_profile(vault: &Vault) -> DevicePluginProfileState {
    let raw = vault.store_ref().get(DEVICE_STORE_PLUGIN_PROFILE_KEY);
    let text = raw.to_qstring();
    if text.trim().is_empty() {
        return DevicePluginProfileState::default();
    }
    let mut state: DevicePluginProfileState = serde_json::from_str(&text).unwrap_or_default();
    state.normalize();
    state
}

/// Persists device-local Layer 3 plugin profile overrides to the notebook's device store.
pub(crate) fn save_device_plugin_profile(
    vault: &mut Vault,
    state: &mut DevicePluginProfileState,
) -> Result<(), String> {
    state.normalize();
    let serialized = serde_json::to_string(state).map_err(|e| e.to_string())?;
    vault
        .store()
        .set(DEVICE_STORE_PLUGIN_PROFILE_KEY, Value::from(serialized));
    vault.store().flush();
    Ok(())
}

/// Returns `true` when raw chat thread bytes look encrypted (`BRLN`/`BRL1`/Meld JSON).
fn is_encrypted_chat_payload(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"BRLN") || bytes.starts_with(b"BRL1") {
        return true;
    }
    std::str::from_utf8(bytes)
        .ok()
        .is_some_and(|text| text.trim_start().starts_with('{') && text.contains("\"encodedData\""))
}

/// Finds an `AgentThread` in `<vault_root>/.brulion/chats/*.json` by `thread_id`, returning
/// `(vault_relative_path, thread)`.
fn find_chat_thread(vault_root: &str, thread_id: &str) -> Option<(String, AgentThread)> {
    let dir = Path::new(vault_root).join(CHATS_FOLDER);
    let entries = std::fs::read_dir(&dir).ok()?;
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".json") && !n.starts_with('.'))
        .collect();
    names.sort();
    for name in names {
        let full = dir.join(&name);
        let Some(bytes) = read_bounded_file(&full, MAX_CHAT_THREAD_BYTES) else {
            continue;
        };
        if is_encrypted_chat_payload(&bytes) {
            continue;
        }
        if let Ok(thread) = serde_json::from_slice::<AgentThread>(&bytes)
            && thread.id == thread_id
        {
            return Some((format!("{CHATS_FOLDER}/{name}"), thread));
        }
    }
    None
}

/// Checks whether `<vault_root>/.brulion/chats/` contains an encrypted sibling for `file_name`.
fn has_encrypted_chat_sibling(vault_root: &str, rel_path: &str) -> bool {
    let base = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let stem = base.strip_suffix(".json").unwrap_or(base);
    let dir = Path::new(vault_root).join(CHATS_FOLDER);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return false;
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .any(|entry| {
            if !is_encrypted_note_path(&entry) {
                return false;
            }
            let lower = entry.to_ascii_lowercase();
            lower.starts_with(&base.to_ascii_lowercase())
                || lower.starts_with(&format!("{}.", stem.to_ascii_lowercase()))
        })
}

/// Builds the `extension_enabled` map from `.brulion/config.json` toggles for discovered plugins.
fn extension_enabled_map(
    vault: &Vault,
    discovered: &[DiscoveredCliPlugin],
) -> BTreeMap<String, bool> {
    let (enabled_cfg, disabled_cfg) = crate::commands::config::read_extension_toggles(vault);
    let mut map = BTreeMap::new();
    for d in discovered {
        let id = &d.record.id;
        let short = &d.short_id;
        if disabled_cfg.contains(id) || disabled_cfg.contains(short) {
            map.insert(id.clone(), false);
        } else if enabled_cfg.contains(id) || enabled_cfg.contains(short) {
            map.insert(id.clone(), true);
        }
    }
    map
}

/// Scope parameters for [`resolve_cli_profile`].
pub(crate) struct CliProfileQuery<'a> {
    pub project_id: Option<&'a str>,
    pub thread_id: Option<&'a str>,
    pub preset_id: Option<&'a str>,
    pub session_preset_id: Option<&'a str>,
    pub session_toolsets: &'a BTreeMap<String, bool>,
    pub notes_access: bool,
    pub read_only: bool,
    pub restricted_mode: bool,
    pub language: &'a str,
}

/// Resolves the 4-layer plugin profile for `nb` and returns `(ResolvedPluginProfileDto, discovered)`.
pub(crate) fn resolve_cli_profile(
    nb: &mut Notebook,
    query: &CliProfileQuery<'_>,
) -> (ResolvedPluginProfileDto, Vec<DiscoveredCliPlugin>) {
    let discovered = discover_cli_plugins(nb, query.language);
    let records: Vec<DiscoveredPluginRecord> =
        discovered.iter().map(|d| d.record.clone()).collect();
    let vault_root = nb.vault().root_path().to_owned();
    let notebook_profile = read_notebook_profile(nb.vault());
    let device_profile = load_device_plugin_profile(nb.vault());
    let ext_enabled = extension_enabled_map(nb.vault(), &discovered);

    let thread = query
        .thread_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|tid| find_chat_thread(&vault_root, tid).map(|(_, t)| t));

    let project_id = query
        .project_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            thread
                .as_ref()
                .map(|t| t.project.clone())
                .filter(|s| !s.is_empty())
        });
    let notes_access = if !query.notes_access {
        false
    } else {
        thread.as_ref().and_then(|t| t.notes_access).unwrap_or(true)
    };

    let session = SessionPluginProfileState {
        preset_id: query
            .session_preset_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        plugins: BTreeMap::new(),
        toolsets: query.session_toolsets.clone(),
        presets: Vec::new(),
    };

    let ctx = ProfileResolveContext {
        project_id,
        thread_preset_id: thread.as_ref().and_then(|t| t.preset_id.clone()),
        explicit_preset_id: query
            .preset_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        thread_switched_tools: thread
            .as_ref()
            .map(|t| t.switched_tools.clone())
            .unwrap_or_default(),
        notes_access,
        read_only: query.read_only,
        restricted_mode: query.restricted_mode,
    };

    let resolved = resolve_plugin_profile(
        &records,
        &notebook_profile,
        &device_profile,
        &ext_enabled,
        &session,
        &ctx,
    );
    (resolved, discovered)
}

fn restricted_mode_from_call(call: &Call<'_>) -> bool {
    call.ctx
        .env("BRULION_RESTRICTED_MODE")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn format_profile_summary(profile: &ResolvedPluginProfileDto) -> String {
    let mut lines = Vec::new();
    let enabled_plugins = profile
        .effective_plugins
        .iter()
        .filter(|p| p.enabled)
        .count();
    let enabled_toolsets = profile
        .effective_toolsets
        .iter()
        .filter(|t| t.enabled)
        .count();
    lines.push(format!(
        "Profile: {enabled_plugins}/{} plugins enabled, {enabled_toolsets}/{} toolsets enabled, {} seams, {} presets",
        profile.effective_plugins.len(),
        profile.effective_toolsets.len(),
        profile.seams.len(),
        profile.presets.len()
    ));
    if let Some(pid) = &profile.active_preset_id {
        lines.push(format!("Active preset: {pid}"));
    }
    for ts in &profile.effective_toolsets {
        let state = if ts.enabled { "enabled" } else { "disabled" };
        let extra = ts
            .locked_reason
            .as_deref()
            .map(|r| format!(", reason={r}"))
            .unwrap_or_default();
        lines.push(format!(
            "  toolset {} [{state}, source={}{extra}] ({} tool(s))",
            ts.key,
            ts.source,
            ts.tools.len()
        ));
    }
    for w in &profile.warnings {
        lines.push(format!("  warning: {w}"));
    }
    lines.join("\n")
}

/// `brulion-cli wasm profile [--project P] [--thread T] [--preset ID] [--app]`
pub(crate) fn wasm_profile(call: &mut Call<'_>) -> CommandResult {
    let project = trimmed(&call.str("project")).to_owned();
    let thread = trimmed(&call.str("thread")).to_owned();
    let preset = trimmed(&call.str("preset")).to_owned();

    if !preset.is_empty() && !is_valid_preset_id(&preset) {
        return call.fail(
            EXIT_USAGE,
            "invalid_preset",
            &tr!("brulion::cli", "Invalid preset id: %1", preset),
            Object::new(),
        );
    }

    if call.flag("app") {
        if call.ctx.remote_mcp {
            return call.fail(
                EXIT_REFUSED,
                "remote_app_refused",
                &tr!(
                    "brulion::cli",
                    "--app is not allowed over a remote MCP connection"
                ),
                Object::new(),
            );
        }
        let mut params = Object::new();
        if !project.is_empty() {
            params.insert("projectId", project);
        }
        if !thread.is_empty() {
            params.insert("threadId", thread);
        }
        if !preset.is_empty() {
            params.insert("presetId", preset);
        }
        return crate::commands::app::app_result(call, "pluginsProfileGet", &params, 20_000);
    }

    let language = call.ctx.language();
    let read_only = call.ctx.globals.read_only;
    let restricted_mode = restricted_mode_from_call(call);
    let session_preset = call.ctx.mcp_session_preset.clone();
    let session_toolsets = call.ctx.mcp_session_toolsets.clone();

    let nb = match call.nb() {
        Some(nb) => nb,
        None => return call.failed(),
    };
    let (profile, _) = resolve_cli_profile(
        nb,
        &CliProfileQuery {
            project_id: (!project.is_empty()).then_some(project.as_str()),
            thread_id: (!thread.is_empty()).then_some(thread.as_str()),
            preset_id: (!preset.is_empty()).then_some(preset.as_str()),
            session_preset_id: session_preset.as_deref(),
            session_toolsets: &session_toolsets,
            notes_access: true,
            read_only,
            restricted_mode,
            language: &language,
        },
    );
    let text = format_profile_summary(&profile);
    let json_val = serde_json::to_value(&profile).unwrap_or(JsonValue::Null);
    call.ok(serde_to_qt_object(&json_val), &text)
}

/// `brulion-cli wasm toolset <key> --scope global|notebook|project|thread [--scope-id ID] (--enable | --disable | --inherit) [--app]`
pub(crate) fn wasm_toolset(call: &mut Call<'_>) -> CommandResult {
    let key = trimmed(&call.str("key")).to_owned();
    let scope = trimmed(&call.str("scope")).to_ascii_lowercase();
    let scope_id = trimmed(&call.str("scopeId")).to_owned();
    let enable = call.flag("enable");
    let disable = call.flag("disable");
    let inherit = call.flag("inherit");

    let chosen_count = usize::from(enable) + usize::from(disable) + usize::from(inherit);
    if chosen_count != 1 {
        return call.fail(
            EXIT_USAGE,
            "invalid_arguments",
            &tr!(
                "brulion::cli",
                "Specify exactly one of --enable, --disable, or --inherit"
            ),
            Object::new(),
        );
    }
    if parse_toolset_key(&key).is_none() {
        return call.fail(
            EXIT_USAGE,
            "invalid_toolset_key",
            &tr!(
                "brulion::cli",
                "Invalid toolset key `%1` (expected `<plugin_id>:<toolset_id>`)",
                key
            ),
            Object::new(),
        );
    }
    if matches!(scope.as_str(), "project" | "thread") && scope_id.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "missing_scope_id",
            &tr!(
                "brulion::cli",
                "--scope-id is required for --scope %1",
                scope
            ),
            Object::new(),
        );
    }

    let enabled_opt = if enable {
        Some(true)
    } else if disable {
        Some(false)
    } else {
        None
    };

    if call.flag("app") {
        if call.ctx.remote_mcp {
            return call.fail(
                EXIT_REFUSED,
                "remote_app_refused",
                &tr!(
                    "brulion::cli",
                    "--app is not allowed over a remote MCP connection"
                ),
                Object::new(),
            );
        }
        let mut params = Object::new();
        params.insert("scope", scope.as_str());
        if !scope_id.is_empty() {
            params.insert("scopeId", scope_id.as_str());
        }
        params.insert("toolsetKey", key.as_str());
        if let Some(b) = enabled_opt {
            params.insert("enabled", b);
        }
        return crate::commands::app::app_result(call, "pluginsToolsetSet", &params, 20_000);
    }

    // Remote MCP callers cannot mutate host-local device scopes (`global`, `project`).
    if call.ctx.remote_mcp && matches!(scope.as_str(), "global" | "project") {
        return call.fail(
            EXIT_REFUSED,
            "device_scope_refused",
            &tr!(
                "brulion::cli",
                "Host-local device scope `%1` cannot be modified over remote MCP",
                scope
            ),
            Object::new(),
        );
    }

    let dry_run = call.dry_run();
    let language = call.ctx.language();
    let read_only = call.ctx.globals.read_only;
    let restricted_mode = restricted_mode_from_call(call);
    let session_preset = call.ctx.mcp_session_preset.clone();
    let session_toolsets = call.ctx.mcp_session_toolsets.clone();
    let now_ms = call.ctx.now().datetime.to_string();
    let _ = now_ms;
    let timestamp_ms = jiff::Timestamp::now().as_millisecond();

    if !dry_run && matches!(scope.as_str(), "notebook" | "thread") && !call.lock() {
        return call.failed();
    }

    let nb = match call.nb() {
        Some(nb) => nb,
        None => return call.failed(),
    };

    let mut diff_text = String::new();
    let mut updated_device: Option<DevicePluginProfileState> = None;
    let mut updated_notebook: Option<ParsedNotebookProfile> = None;
    let mut updated_thread: Option<AgentThread> = None;

    match scope.as_str() {
        "global" => {
            let mut dev = load_device_plugin_profile(nb.vault());
            match enabled_opt {
                Some(b) => {
                    dev.toolsets.insert(key.clone(), b);
                }
                None => {
                    dev.toolsets.remove(&key);
                }
            }
            if !dry_run {
                if let Err(err) = save_device_plugin_profile(nb.vault(), &mut dev) {
                    return call.fail(EXIT_INTERNAL, "write_failed", &err, Object::new());
                }
            } else {
                dev.normalize();
                updated_device = Some(dev);
            }
        }
        "project" => {
            let mut dev = load_device_plugin_profile(nb.vault());
            let entry = dev.project_toolsets.entry(scope_id.clone()).or_default();
            match enabled_opt {
                Some(b) => {
                    entry.insert(key.clone(), b);
                }
                None => {
                    entry.remove(&key);
                }
            }
            if !dry_run {
                if let Err(err) = save_device_plugin_profile(nb.vault(), &mut dev) {
                    return call.fail(EXIT_INTERNAL, "write_failed", &err, Object::new());
                }
            } else {
                dev.normalize();
                updated_device = Some(dev);
            }
        }
        "notebook" => {
            let before = nb.vault().read_text(VAULT_PROFILE_PATH).unwrap_or_default();
            let mut data = if before.is_empty() {
                brulion_app_shell::NotebookProfileData::default()
            } else {
                parse_notebook_profile_toml(&before, VAULT_PROFILE_PATH).data
            };
            match enabled_opt {
                Some(b) => {
                    data.toolsets.insert(key.clone(), b);
                }
                None => {
                    data.toolsets.remove(&key);
                }
            }
            let after = serialize_notebook_profile_toml(&data);
            diff_text = unified_diff(&before, &after, VAULT_PROFILE_PATH, VAULT_PROFILE_PATH);
            if !dry_run {
                if !nb
                    .vault()
                    .write_text(VAULT_PROFILE_PATH, &after, ChangeSource::External)
                {
                    return call.fail(
                        EXIT_INTERNAL,
                        "write_failed",
                        &tr!("brulion::cli", "Could not write %1", VAULT_PROFILE_PATH),
                        Object::new(),
                    );
                }
            } else {
                let note_text = nb.vault().settings_note_text().to_owned();
                let block = extract_plugins_block(&note_text);
                let note_profile = (!block.trim().is_empty())
                    .then(|| parse_notebook_profile_toml(&block, "Notebook settings.md"));
                let file_profile = Some(parse_notebook_profile_toml(&after, VAULT_PROFILE_PATH));
                updated_notebook = Some(merge_notebook_profiles(file_profile, note_profile));
            }
        }
        "thread" => {
            let vault_root = nb.vault().root_path().to_owned();
            let Some((rel_path, mut thread)) = find_chat_thread(&vault_root, &scope_id) else {
                return call.fail(
                    EXIT_NOT_FOUND,
                    "thread_not_found",
                    &tr!("brulion::cli", "Agent thread not found: %1", scope_id),
                    Object::new(),
                );
            };
            if has_encrypted_chat_sibling(&vault_root, &rel_path) {
                return call.fail(
                    EXIT_CONFLICT,
                    "note_encrypted",
                    &tr!(
                        "brulion::cli",
                        "Cannot update encrypted agent thread: %1",
                        scope_id
                    ),
                    Object::new(),
                );
            }
            let before = nb.vault().read_text(&rel_path).unwrap_or_default();
            match enabled_opt {
                Some(b) => {
                    thread.switched_tools.insert(key.clone(), b);
                }
                None => {
                    thread.switched_tools.remove(&key);
                }
            }
            thread.updated_at_ms = timestamp_ms;
            let after = match serde_json::to_string_pretty(&thread) {
                Ok(s) => s,
                Err(e) => {
                    return call.fail(
                        EXIT_INTERNAL,
                        "serialize_failed",
                        &e.to_string(),
                        Object::new(),
                    );
                }
            };
            diff_text = unified_diff(&before, &after, &rel_path, &rel_path);
            if !dry_run {
                if !nb
                    .vault()
                    .write_text(&rel_path, &after, ChangeSource::External)
                {
                    return call.fail(
                        EXIT_INTERNAL,
                        "write_failed",
                        &tr!("brulion::cli", "Could not write %1", rel_path),
                        Object::new(),
                    );
                }
            } else {
                updated_thread = Some(thread);
            }
        }
        other => {
            return call.fail(
                EXIT_USAGE,
                "bad_scope",
                &tr!(
                    "brulion::cli",
                    "Invalid scope `%1` (expected global, notebook, project, or thread)",
                    other
                ),
                Object::new(),
            );
        }
    }

    // Resolve resulting profile (reflecting dry-run overlay if `--dry-run` was set).
    let profile = if dry_run {
        let discovered = discover_cli_plugins(nb, &language);
        let records: Vec<DiscoveredPluginRecord> =
            discovered.iter().map(|d| d.record.clone()).collect();
        let notebook_profile =
            updated_notebook.unwrap_or_else(|| read_notebook_profile(nb.vault()));
        let device_profile =
            updated_device.unwrap_or_else(|| load_device_plugin_profile(nb.vault()));
        let ext_enabled = extension_enabled_map(nb.vault(), &discovered);
        let session = SessionPluginProfileState {
            preset_id: session_preset,
            plugins: BTreeMap::new(),
            toolsets: session_toolsets,
            presets: Vec::new(),
        };
        let ctx = ProfileResolveContext {
            project_id: if scope == "project" {
                Some(scope_id.clone())
            } else {
                updated_thread
                    .as_ref()
                    .map(|t| t.project.clone())
                    .filter(|s| !s.is_empty())
            },
            thread_preset_id: updated_thread.as_ref().and_then(|t| t.preset_id.clone()),
            explicit_preset_id: None,
            thread_switched_tools: updated_thread
                .as_ref()
                .map(|t| t.switched_tools.clone())
                .unwrap_or_default(),
            notes_access: updated_thread
                .as_ref()
                .and_then(|t| t.notes_access)
                .unwrap_or(true),
            read_only,
            restricted_mode,
        };
        resolve_plugin_profile(
            &records,
            &notebook_profile,
            &device_profile,
            &ext_enabled,
            &session,
            &ctx,
        )
    } else {
        resolve_cli_profile(
            nb,
            &CliProfileQuery {
                project_id: (scope == "project").then_some(scope_id.as_str()),
                thread_id: (scope == "thread").then_some(scope_id.as_str()),
                preset_id: None,
                session_preset_id: session_preset.as_deref(),
                session_toolsets: &session_toolsets,
                notes_access: true,
                read_only,
                restricted_mode,
                language: &language,
            },
        )
        .0
    };

    let mut out = Object::new();
    out.insert("scope", scope.as_str());
    if !scope_id.is_empty() {
        out.insert("scopeId", scope_id.as_str());
    }
    out.insert("toolsetKey", key.as_str());
    match enabled_opt {
        Some(b) => out.insert("enabled", b),
        None => out.insert("enabled", Value::Null),
    }
    out.insert("dryRun", dry_run);
    if call.ctx.globals.diff && !diff_text.is_empty() {
        out.insert("diff", diff_text.as_str());
    }
    let profile_json = serde_json::to_value(&profile).unwrap_or(JsonValue::Null);
    out.insert("profile", serde_to_qt(&profile_json));

    let action = match enabled_opt {
        Some(true) => "enabled",
        Some(false) => "disabled",
        None => "inherited",
    };
    let text = if dry_run {
        format!("Dry run: would set {key} ({scope}) -> {action}")
    } else {
        format!("Updated {key} ({scope}) -> {action}")
    };
    call.ok(out, &text)
}

/// `brulion-cli wasm seams [--seam tools|prompt-sections|importer|exporter|webhook-trigger] [--app]`
pub(crate) fn wasm_seams(call: &mut Call<'_>) -> CommandResult {
    let seam_filter = trimmed(&call.str("seam")).to_owned();

    if call.flag("app") {
        if call.ctx.remote_mcp {
            return call.fail(
                EXIT_REFUSED,
                "remote_app_refused",
                &tr!(
                    "brulion::cli",
                    "--app is not allowed over a remote MCP connection"
                ),
                Object::new(),
            );
        }
        let app_res =
            crate::commands::app::app_result(call, "pluginsProfileGet", &Object::new(), 20_000);
        if app_res.error.is_some() || call.dry_run() {
            return app_res;
        }
        let all_seams = app_res.value.get("seams").to_array();
        let filtered: Vec<Value> = all_seams
            .into_iter()
            .filter(|s| seam_filter.is_empty() || s.get("seam").to_qstring() == seam_filter)
            .collect();
        let mut out = Object::new();
        out.insert("seams", filtered);
        if seam_filter.is_empty() || seam_filter == "tools" {
            out.insert("toolsets", app_res.value.get("effectiveToolsets").clone());
        }
        out.insert("warnings", app_res.value.get("warnings").clone());
        return call.ok(out, "");
    }

    let language = call.ctx.language();
    let read_only = call.ctx.globals.read_only;
    let restricted_mode = restricted_mode_from_call(call);
    let session_preset = call.ctx.mcp_session_preset.clone();
    let session_toolsets = call.ctx.mcp_session_toolsets.clone();

    let nb = match call.nb() {
        Some(nb) => nb,
        None => return call.failed(),
    };
    let (profile, _) = resolve_cli_profile(
        nb,
        &CliProfileQuery {
            project_id: None,
            thread_id: None,
            preset_id: None,
            session_preset_id: session_preset.as_deref(),
            session_toolsets: &session_toolsets,
            notes_access: true,
            read_only,
            restricted_mode,
            language: &language,
        },
    );

    let filtered_seams: Vec<_> = profile
        .seams
        .iter()
        .filter(|s| seam_filter.is_empty() || s.seam == seam_filter)
        .collect();

    let mut lines = Vec::new();
    for s in &filtered_seams {
        lines.push(format!(
            "{}  {}:{}  [{}]  ({})",
            s.seam,
            s.plugin_id,
            s.key,
            if s.enabled { "enabled" } else { "disabled" },
            s.label
        ));
    }
    if seam_filter.is_empty() || seam_filter == "tools" {
        for ts in &profile.effective_toolsets {
            lines.push(format!(
                "tools  {}  [{}]  ({} tool(s))",
                ts.key,
                if ts.enabled { "enabled" } else { "disabled" },
                ts.tools.len()
            ));
        }
    }

    let mut out = Object::new();
    let seams_json = serde_json::to_value(&filtered_seams).unwrap_or(JsonValue::Array(Vec::new()));
    out.insert("seams", serde_to_qt(&seams_json));
    if seam_filter.is_empty() || seam_filter == "tools" {
        let ts_json = serde_json::to_value(&profile.effective_toolsets)
            .unwrap_or(JsonValue::Array(Vec::new()));
        out.insert("toolsets", serde_to_qt(&ts_json));
    }
    out.insert(
        "warnings",
        Value::Array(
            profile
                .warnings
                .iter()
                .map(|w| Value::from(w.as_str()))
                .collect(),
        ),
    );
    call.ok(out, &lines.join("\n"))
}

/// `brulion-cli wasm presets [--app]`
pub(crate) fn wasm_presets(call: &mut Call<'_>) -> CommandResult {
    if call.flag("app") {
        if call.ctx.remote_mcp {
            return call.fail(
                EXIT_REFUSED,
                "remote_app_refused",
                &tr!(
                    "brulion::cli",
                    "--app is not allowed over a remote MCP connection"
                ),
                Object::new(),
            );
        }
        return crate::commands::app::app_result(call, "agentsPresetsList", &Object::new(), 20_000);
    }

    let language = call.ctx.language();
    let read_only = call.ctx.globals.read_only;
    let restricted_mode = restricted_mode_from_call(call);
    let session_preset = call.ctx.mcp_session_preset.clone();
    let session_toolsets = call.ctx.mcp_session_toolsets.clone();

    let nb = match call.nb() {
        Some(nb) => nb,
        None => return call.failed(),
    };
    let (profile, _) = resolve_cli_profile(
        nb,
        &CliProfileQuery {
            project_id: None,
            thread_id: None,
            preset_id: None,
            session_preset_id: session_preset.as_deref(),
            session_toolsets: &session_toolsets,
            notes_access: true,
            read_only,
            restricted_mode,
            language: &language,
        },
    );

    let mut lines = Vec::new();
    for p in &profile.presets {
        lines.push(format!("{} [{}] — {}", p.id, p.source, p.label));
    }
    let mut out = Object::new();
    let presets_json =
        serde_json::to_value(&profile.presets).unwrap_or(JsonValue::Array(Vec::new()));
    out.insert("presets", serde_to_qt(&presets_json));
    out.insert(
        "warnings",
        Value::Array(
            profile
                .warnings
                .iter()
                .map(|w| Value::from(w.as_str()))
                .collect(),
        ),
    );
    call.ok(out, &lines.join("\n"))
}
