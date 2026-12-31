//! WebAssembly plugins (`brulion-cli wasm list | pack | check | run`):
//! manages special-folder WASM plugin notes (`Plugins/` / `Wtyczki/` / `Erweiterungen/`) and
//! built-in WASM plugins over `brulion-wasm-plugins` (`wasmi`).

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use brulion_extensions::builtin::{builtin_extension, builtin_for};
use brulion_extensions::notebookhost::NotebookHost;
use brulion_extensions::pageextension::{extension_id, permissions_from};
use brulion_extensions::{Host, Variant, VariantExt, VariantMap, vtext};
use brulion_qtjson::{Object, Value, parse as parse_json};
use brulion_text::fold_key;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::ChangeSource;
use brulion_wasm_plugins::{
    PackPluginOptions, WasmEngine, WasmLimits, WasmPayloadSource, WasmPlugin, builtin_wasm_plugin,
    builtin_wasm_plugins, check_wasm_plugin, check_wasm_plugin_page, default_plugin_folder,
    is_wasm_plugin_folder, is_wasm_plugin_page, pack_wasm_plugin_note, read_wasm_plugin_page,
    wasm_plugin_hash,
};

use crate::commands::common::{
    extension_host_options, json_object_to_variant_map, variant_json, variant_map_json,
};
use crate::context::Call;
use crate::notes::trimmed;
use crate::output::unified_diff;
use crate::types::{CommandResult, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_PARSE, EXIT_USAGE};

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
