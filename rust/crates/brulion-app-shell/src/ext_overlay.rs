//! Cross-platform, `Send + Sync`-safe WebAssembly extension runtime cache, declarative
//! `brulion.app.*` overlay aggregator, and shared `viewtree -> ExtNodeDto` serializer.
//!
//! Because `AppShell` must remain `Send + 'static` (`src-tauri` stores it behind a `Mutex`) while
//! `WasmEngine` and `NotebookHost` hold `Rc<RefCell<_>>` (`!Send`), `AppShell` keeps only
//! `Send + Sync` state here (`wasmi::Engine`, pre-compiled `wasmi::Module`s, cached manifest
//! summaries, and optional host-pushed Luau overlays) and instantiates stack-local `WasmEngine`s
//! on demand (< 1 ms from cached modules) identically on Desktop, Android, and Browser WASM.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use brulion_dates::{decimal_comma, iso_date};
use brulion_extensions::appapi::{
    Contribution, notebook_setting, notebook_setting_change, notebook_setting_rows,
    notebook_setting_value,
};
use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::macros::{macro_view_from, variable_text_from};
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::themepage::is_theme_page;
use brulion_extensions::viewtree::{
    self, CardPart, ChartKind, CheckState, Control, Line, LineContent, MenuItem, Target, TextSize,
    check_state_name, day_state_name, tone_name,
};
use brulion_extensions::{CommandInfo, Status, Variant, VariantExt, VariantMap, vtext};
use brulion_host::Clock;
use brulion_index::VaultIndex;
use brulion_markdown::types::NoteMode;
use brulion_markdown::{MacroViewState, journal_date_from_path, macro_arguments};
use brulion_notebook::{build_index, dialect_config, vault_config_json};
use brulion_periodic::{Period, is_usable_format};
use brulion_qtjson::Value as QtJsonValue;
use brulion_util::paths as vault_paths;
use brulion_util::strings::utf16_len;
use brulion_vault::config::{VaultConfig, apply_flashcards_config, is_usable_journal_format};
use brulion_vault::{ChangeSource, Vault, VaultClock, VaultFs};
use brulion_wasm_plugins::{
    AppDecorator, WasmEngine, WasmInspectSummary, WasmLimits, WasmPlugin, WasmiEngine, WasmiModule,
    builtin_wasm_plugin, compile_module, inspect_wasm_compiled, is_wasm_plugin_folder,
    is_wasm_plugin_page, new_wasmi_engine, variant_to_json,
};
use jiff::civil::{DateTime, Time};
use jiff::tz::TimeZone;
use serde_json::{Value as JsonValue, json};

use crate::ext_registry::{
    builtin_extension_title, canonical_extension_id, is_builtin_extension_id,
    is_extension_enabled_for_vault,
};
use crate::extensions_m9b::{ExtensionApproval, is_extension_approved, verify_extension_approval};
use crate::protocol::{
    ExtensionAppOverlayDto, ExtensionCommandRef, ExtensionContributionDto, ExtensionDecoratorDto,
    ExtensionDestinationDto, ExtensionInputRuleDto, ExtensionPaletteCommandDto,
    ExtensionSandboxRenderViewParams, ExtensionSandboxRenderViewResult, ExtensionTagStyleDto,
    ExtensionViewRef, ExtensionViewReplacementDto, UiLanguage,
};
use crate::slot_resolver::{is_protected_slot, parse_slot_cardinality};
use crate::theme::theme_layer_css_variables;
use crate::vault_ops::sync_vault_events;

/// Returns `true` for any setting key that touches secrets, credentials, sync accounts, App Lock,
/// encryption timeouts, AI keys/providers, remote control/IPC/MCP/ACP, outside links, or consent
/// gates (`docs/THREAT_MODEL.md` & `docs/EXTENSIONS.md` "The app").
///
/// Extensions MUST NEVER read or mutate these keys via `brulion.app.{settings,get,set}`.
pub fn is_restricted_app_setting(raw_key: &str) -> bool {
    let norm: String = raw_key
        .trim()
        .chars()
        .filter(|c| !matches!(c, '_' | '-' | '.' | '/' | ' '))
        .flat_map(char::to_lowercase)
        .collect();
    if norm.is_empty() {
        return false;
    }
    const EXACT: &[&str] = &[
        // App Lock & encryption
        "biometricunlock",
        "screensecurity",
        "backgroundlockminutes",
        "encryptionkeytimeoutminutes",
        "applock",
        "applockpin",
        "pin",
        "pinhash",
        "lock",
        "lockpin",
        "encryption",
        "passphrase",
        "recoverykey",
        "encryptionkey",
        "encryptionpassphrase",
        "keyring",
        "secret",
        "secrets",
        // AI keys & providers
        "ai",
        "aiprovider",
        "aiapikey",
        "apikey",
        "aiendpoint",
        "aibaseurl",
        "aiurl",
        "aikey",
        "aitoken",
        "aimodel",
        "openaikey",
        "anthropickey",
        "geminikey",
        "openrouterkey",
        // Sync accounts, credentials & tokens
        "sync",
        "syncaccount",
        "syncaccounts",
        "syncurl",
        "syncusername",
        "syncpassword",
        "synctoken",
        "synckey",
        "webdavurl",
        "webdavusername",
        "webdavpassword",
        "nextcloud",
        "nextcloudurl",
        "nextcloudpassword",
        "githubtoken",
        "caldavurl",
        "caldavusername",
        "caldavpassword",
        "syncthingapikey",
        "syncthingurl",
        "e2eepassphrase",
        "e2eekey",
        // Remote control, IPC, MCP, ACP & automation keys
        "remotecontrol",
        "ipcenabled",
        "ipcsocket",
        "ipctoken",
        "mcp",
        "mcpenabled",
        "mcppassword",
        "mcptoken",
        "acp",
        "acpenabled",
        "acptoken",
        "acphost",
        "webhook",
        "webhooks",
        "automationkey",
        "uripolicy",
        // Trust / privacy consent boundaries
        "followsoutsidelinks",
        "webpicturesshown",
        "autoloadmediaembeds",
        "autoloadsocialembeds",
        "autoloadlinkpreviews",
        "autosavelinksoffline",
        "restrictedmode",
        // Device-local desktop layout preferences
        "sidebarwidth",
        "showallfiletypes",
        // Stage 4/5 device-local plugin profile, switchedTools, and local Blood/dev toolchain settings
        "pluginprofile",
        "devicepluginoverrides",
        "switchedtools",
        "bloodtoolchainpath",
        "bloodbinarypath",
        "bloodpath",
        "bloodbin",
        "bloodwasmld",
        "devplugindirs",
    ];
    if EXACT.contains(&norm.as_str()) {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "applock",
        "biometric",
        "encryptionkey",
        "remotecontrol",
        "syncaccount",
        "syncpassword",
        "synctoken",
        "webdav",
        "caldav",
        "syncthing",
        "e2ee",
        "aiapi",
        "apikey",
        "githubtoken",
        "automationkey",
        "mcppassword",
        "mcptoken",
        "acptoken",
        "pluginprofile",
        "devicepluginoverrides",
        "switchedtools",
        "bloodtoolchain",
        "bloodbinary",
        "bloodpath",
        "bloodbin",
        "bloodwasmld",
        "devplugindir",
    ];
    PREFIXES.iter().any(|p| norm.starts_with(p))
}

fn qt_json_to_variant(val: &QtJsonValue) -> Variant {
    match val {
        QtJsonValue::Null | QtJsonValue::Undefined => Variant::Null,
        QtJsonValue::Bool(b) => Variant::Bool(*b),
        QtJsonValue::Integer(n) => Variant::Int(*n),
        QtJsonValue::Double(d) => Variant::Double(*d),
        QtJsonValue::String(s) => Variant::String(s.as_str().to_owned()),
        QtJsonValue::Array(items) => Variant::List(items.iter().map(qt_json_to_variant).collect()),
        QtJsonValue::Object(obj) => {
            let mut map = VariantMap::new();
            for (k, v) in obj.iter() {
                map.insert(k.as_str().to_owned(), qt_json_to_variant(v));
            }
            Variant::Map(map)
        }
    }
}

/// Converts a [`VaultConfig`] into the `VariantMap` shape expected by
/// `brulion_extensions::appapi::notebook_setting_value` and `notebook_setting_rows`.
pub fn vault_config_variant_map(config: &VaultConfig) -> VariantMap {
    let obj = vault_config_json(config);
    let mut map = VariantMap::new();
    for (k, v) in obj.iter() {
        map.insert(k.as_str().to_owned(), qt_json_to_variant(v));
    }
    map
}

fn parse_hh_mm(raw: &str) -> Option<(i8, i8)> {
    let (h, m) = raw.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    if !h.bytes().all(|b| b.is_ascii_digit()) || !m.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hh: i8 = h.parse().ok()?;
    let mm: i8 = m.parse().ok()?;
    if (0..=23).contains(&hh) && (0..=59).contains(&mm) {
        Some((hh, mm))
    } else {
        None
    }
}

fn apply_vault_config_patch_checked(
    config: &mut VaultConfig,
    patch: &VariantMap,
) -> Result<(), String> {
    let mut next = config.clone();
    for (key, value) in patch {
        match key.as_str() {
            "journalsFolder" => next.journals_folder = vault_paths::normalize(&value.to_qstring()),
            "journalFileFormat" => {
                let raw = value.to_qstring();
                let fmt = raw.trim();
                if !is_usable_journal_format(fmt) {
                    return Err(format!(
                        "“journalFileFormat” must name a distinct file for every day (not “{fmt}”)"
                    ));
                }
                next.journal_file_format = fmt.to_owned();
            }
            "newPagesFolder" => next.new_pages_folder = vault_paths::normalize(&value.to_qstring()),
            "attachmentsFolder" => {
                next.attachments_folder = vault_paths::normalize(&value.to_qstring());
            }
            "templatesFolder" => {
                next.templates_folder = vault_paths::normalize(&value.to_qstring());
            }
            "journalTemplate" => {
                next.journal_template = vault_paths::normalize(&value.to_qstring());
            }
            "weeklyFolder" => next.weekly_folder = vault_paths::normalize(&value.to_qstring()),
            "weeklyFileFormat" => {
                let raw = value.to_qstring();
                let fmt = raw.trim();
                if !is_usable_format(Period::Week, fmt) {
                    return Err(format!(
                        "“weeklyFileFormat” must name a distinct file for every week (not “{fmt}”)"
                    ));
                }
                next.weekly_file_format = fmt.to_owned();
            }
            "weeklyTemplate" => next.weekly_template = vault_paths::normalize(&value.to_qstring()),
            "monthlyFolder" => next.monthly_folder = vault_paths::normalize(&value.to_qstring()),
            "monthlyFileFormat" => {
                let raw = value.to_qstring();
                let fmt = raw.trim();
                if !is_usable_format(Period::Month, fmt) {
                    return Err(format!(
                        "“monthlyFileFormat” must name a distinct file for every month (not “{fmt}”)"
                    ));
                }
                next.monthly_file_format = fmt.to_owned();
            }
            "monthlyTemplate" => {
                next.monthly_template = vault_paths::normalize(&value.to_qstring());
            }
            "defaultReminderTime" => {
                let raw = value.to_qstring();
                let trimmed = raw.trim();
                let Some((hh, mm)) = parse_hh_mm(trimmed) else {
                    return Err(format!(
                        "“defaultReminderTime” must be \"HH:mm\" (not “{trimmed}”)"
                    ));
                };
                let time = Time::new(hh, mm, 0, 0).map_err(|e| e.to_string())?;
                next.default_reminder_time = time;
            }
            "weekStartsOn" => {
                let day = value.to_i64();
                if !(1..=7).contains(&day) {
                    return Err("“weekStartsOn” must be monday … sunday".to_owned());
                }
                next.week_starts_on = day as u8;
            }
            "journalMode" => match value.to_qstring().to_lowercase().as_str() {
                "outline" => next.journal_mode = NoteMode::Outline,
                "document" => next.journal_mode = NoteMode::Document,
                other => {
                    return Err(format!(
                        "“journalMode” is outline or document (not “{other}”)"
                    ));
                }
            },
            "pageMode" => match value.to_qstring().to_lowercase().as_str() {
                "outline" => next.page_mode = NoteMode::Outline,
                "document" => next.page_mode = NoteMode::Document,
                other => {
                    return Err(format!("“pageMode” is outline or document (not “{other}”)"));
                }
            },
            "flashcards" => {
                let Variant::Map(fc_map) = value else {
                    return Err("invalid flashcards setting value".to_owned());
                };
                if !apply_flashcards_config(&mut next.flashcards, fc_map) {
                    return Err("invalid flashcards setting value".to_owned());
                }
            }
            "themePage" => {
                let path = vault_paths::normalize(&value.to_qstring());
                if !path.is_empty() && !vault_paths::is_markdown(&path) {
                    return Err(
                        "“themePage” must be \"\" or the path of a theme page (a Markdown page tagged #theme)"
                            .to_owned(),
                    );
                }
                next.theme_page = path;
            }
            other => return Err(format!("unknown notebook setting “{other}”")),
        }
    }
    *config = next;
    Ok(())
}

/// Validates and persists a notebook setting (`.brulion/config.json`) if `key` is a known
/// notebook setting (`brulion_extensions::appapi::notebook_setting`).
///
/// Returns:
/// - `Ok(true)` when `key` is a notebook setting and was validated and persisted;
/// - `Ok(false)` when `key` is not a notebook setting (caller may check device settings);
/// - `Err(msg)` when validation or saving `.brulion/config.json` fails.
pub fn validate_and_apply_notebook_setting(
    vault: &mut Vault,
    index: &VaultIndex,
    key: &str,
    value: &Variant,
) -> Result<bool, String> {
    let Some(setting) = notebook_setting(key) else {
        return Ok(false);
    };
    let normalized = match setting.kind {
        "toggle" => match value {
            Variant::Bool(b) => Variant::Bool(*b),
            _ => return Err(format!("“{key}” is true or false")),
        },
        "choice" => match value {
            Variant::String(s) if setting.options.contains(&s.as_str()) => {
                Variant::String(s.clone())
            }
            _ => {
                return Err(format!("“{key}” is one of {}", setting.options.join(", ")));
            }
        },
        "path" => {
            let Variant::String(raw) = value else {
                return Err(format!(
                    "“{key}” is a path in the notebook, from its root (\"\": the root)"
                ));
            };
            let path = vault_paths::normalize(raw);
            let has_parent = raw.split(['/', '\\']).any(|part| part == "..");
            let has_abs = raw.starts_with('/')
                || raw.starts_with('\\')
                || (raw.len() >= 2 && raw.as_bytes()[1] == b':');
            if raw.contains('\n')
                || raw.contains('\r')
                || utf16_len(raw) > 300
                || has_parent
                || has_abs
                || (!path.is_empty() && vault_paths::is_ignored(&path))
            {
                return Err(format!(
                    "“{key}” is a path in the notebook, from its root (\"\": the root)"
                ));
            }
            if key == "themePage" && !path.is_empty() {
                let valid_theme = index.note(&path).is_some_and(is_theme_page);
                if !valid_theme {
                    return Err(
                        "“themePage” is \"\" or the path of a theme page (a page tagged #theme)"
                            .to_owned(),
                    );
                }
            }
            Variant::String(path)
        }
        _ => {
            let Variant::String(s) = value else {
                return Err(format!(
                    "“{key}” is one line of text (at most 200 characters)"
                ));
            };
            if utf16_len(s) > 200 || s.contains('\n') || s.contains('\r') {
                return Err(format!(
                    "“{key}” is one line of text (at most 200 characters)"
                ));
            }
            Variant::String(s.clone())
        }
    };

    let patch = notebook_setting_change(setting, &normalized);
    let mut cfg = vault.config().clone();
    apply_vault_config_patch_checked(&mut cfg, &patch)?;
    if !vault.save_config(&cfg) {
        let err = vault.error_string().to_owned();
        return Err(if err.is_empty() {
            format!("failed to save notebook setting “{key}”")
        } else {
            err
        });
    }
    Ok(true)
}

/// Serves `brulion.app` operations for the shell's WASM view sandbox (`render_wasm_view`),
/// where there is no live desktop window controller attached.
///
/// Notebook settings (`settings`, `get`, and `set` when `allow_app_writes` is true) are genuinely
/// read and persisted to `.brulion/config.json`; restricted/sensitive settings are explicitly
/// refused; and any window/device operation unavailable in this host returns an explicit error
/// naming the operation rather than silently succeeding.
#[allow(clippy::too_many_arguments)]
pub fn handle_overlay_app_operation(
    vault: &Rc<RefCell<Vault>>,
    index: &Rc<RefCell<VaultIndex>>,
    lang_code: &str,
    extension_id: &str,
    view_id: &str,
    allow_app_writes: bool,
    config_mutated: &Rc<RefCell<bool>>,
    operation: &str,
    args: &VariantMap,
) -> Result<Variant, String> {
    match operation {
        "state" => {
            let platform = if cfg!(target_arch = "wasm32") {
                "wasm"
            } else {
                std::env::consts::OS
            };
            let mut route = VariantMap::new();
            route.insert("view".into(), vtext("extension"));
            route.insert("extension".into(), vtext(extension_id));
            route.insert("name".into(), vtext(view_id));

            let mut state = VariantMap::new();
            state.insert("view".into(), vtext("extension"));
            state.insert("route".into(), Variant::Map(route));
            state.insert("platform".into(), vtext(platform));
            state.insert(
                "touch".into(),
                Variant::Bool(cfg!(any(target_os = "android", target_os = "ios"))),
            );
            state.insert("narrow".into(), Variant::Bool(false));
            state.insert("dark".into(), Variant::Bool(false));
            state.insert("width".into(), Variant::Int(0));
            state.insert("height".into(), Variant::Int(0));
            state.insert("sidePanel".into(), Variant::Bool(false));
            state.insert("language".into(), vtext(lang_code));
            state.insert("version".into(), vtext(env!("CARGO_PKG_VERSION")));
            Ok(Variant::Map(state))
        }
        "settings" => {
            let cfg = vault_config_variant_map(vault.borrow().config());
            Ok(Variant::List(notebook_setting_rows(&cfg)))
        }
        "get" => {
            let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
            if is_restricted_app_setting(&key) {
                return Err(format!(
                    "setting “{key}” is restricted and cannot be accessed by extensions"
                ));
            }
            let cfg = vault_config_variant_map(vault.borrow().config());
            match notebook_setting(&key) {
                Some(setting) => Ok(notebook_setting_value(setting, &cfg)),
                None => Err(format!(
                    "setting “{key}” is not available in this host (only notebook settings can be read here)"
                )),
            }
        }
        "set" => {
            let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
            if is_restricted_app_setting(&key) {
                return Err(format!(
                    "setting “{key}” is restricted and cannot be changed by extensions"
                ));
            }
            if !allow_app_writes {
                return Err(
                    "brulion.app.set is not permitted during read-only view rendering or without the `app` permission"
                        .to_owned(),
                );
            }
            let value = args.get("value").cloned().unwrap_or(Variant::Null);
            let applied = validate_and_apply_notebook_setting(
                &mut vault.borrow_mut(),
                &index.borrow(),
                &key,
                &value,
            )?;
            if applied {
                let md_cfg = brulion_notebook::dialect_config(vault.borrow().config());
                index.borrow_mut().set_config(md_cfg);
                *config_mutated.borrow_mut() = true;
                Ok(Variant::Null)
            } else {
                Err(format!(
                    "setting “{key}” is not available in this host (only notebook settings can be changed here)"
                ))
            }
        }
        "commands" | "navigate" | "open" | "back" | "run" | "toast" => Err(format!(
            "brulion.app.{operation} is not supported in this host environment"
        )),
        other => Err(format!("unsupported brulion.app operation “{other}”")),
    }
}

/// The longest label (or extension title) the palette and the navigation show of an extension, in
/// characters: as a label of `brulion.app.contribute`.
pub const MAX_EXTENSION_LABEL_CHARS: usize = 100;

/// The most commands the palette takes of one extension.
pub const MAX_PALETTE_COMMANDS: usize = 256;

/// A text an extension names something with, as the app's own lists show it: one line, no control
/// characters and none that is invisible or turns the direction of the text around it, at most
/// [`MAX_EXTENSION_LABEL_CHARS`] long; `fallback`, cleaned the same way, when nothing is left.
pub fn one_line_label(raw: &str, fallback: &str) -> String {
    let clean = |text: &str| {
        let mut out = String::new();
        let mut chars = 0usize;
        let mut gap = false;
        for c in text.chars() {
            if c.is_whitespace() || c.is_control() {
                gap = !out.is_empty();
                continue;
            }
            if is_invisible_format(c) {
                continue;
            }
            let needed = 1 + usize::from(gap);
            if chars + needed > MAX_EXTENSION_LABEL_CHARS {
                if chars == MAX_EXTENSION_LABEL_CHARS {
                    out.pop();
                }
                out.push('…');
                return out;
            }
            if gap {
                out.push(' ');
                gap = false;
            }
            out.push(c);
            chars += needed;
        }
        out
    };
    let label = clean(raw);
    if label.is_empty() {
        clean(fallback)
    } else {
        label
    }
}

/// Characters that draw nothing but change how the text around them reads: direction marks,
/// overrides and isolates, zero-width spaces, invisible operators, tag characters. The zero-width
/// joiners stay: emoji and several scripts need them.
fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}'
    )
}

/// What the compiled module of a built-in plugin is cached by.
pub(crate) fn builtin_module_hash(id: &str, plugin: &WasmPlugin) -> String {
    format!("builtin:{id}:{}", plugin.bytes.len())
}

/// The offered ones of an extension's `commands` as the palette shows them.
pub fn palette_commands<'a>(
    extension: &str,
    extension_title: &str,
    commands: impl IntoIterator<Item = &'a CommandInfo>,
) -> Vec<ExtensionPaletteCommandDto> {
    let title = one_line_label(extension_title, extension);
    commands
        .into_iter()
        .filter(|c| c.is_offered())
        .take(MAX_PALETTE_COMMANDS)
        .map(|c| ExtensionPaletteCommandDto {
            extension: extension.to_owned(),
            extension_title: title.clone(),
            command_id: c.name.clone(),
            label: one_line_label(&c.label, &c.name),
            key: suggested_key(&c.key),
        })
        .collect()
}

/// The most characters of a suggested shortcut (`brulion.command`'s `key` is cut to as many).
const MAX_SUGGESTED_KEY_CHARS: usize = 64;

/// A command's suggested shortcut (`key`) as the lists carry it: one chord written without
/// spaces, control or invisible characters (`"Ctrl+Alt+W"`). Whether the window may take it is
/// the window's to decide (docs/EXTENSIONS.md "Commands"); anything else is no suggestion.
pub fn suggested_key(raw: &str) -> Option<String> {
    let key = raw.trim();
    let clean = !key.is_empty()
        && key.chars().count() <= MAX_SUGGESTED_KEY_CHARS
        && !key
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || is_invisible_format(c));
    clean.then(|| key.to_owned())
}

/// Canonical target view key used to deduplicate and guard `replaceView` targets
/// (`"journals"` from `docs/EXTENSIONS.md` maps to the app destination `"journal"`).
pub fn normalize_replaceable_view_id(raw: &str) -> &str {
    match raw {
        "journals" => "journal",
        other => other,
    }
}

/// Converts a `brulion_extensions::VariantMap` into a `serde_json::Map` for RPC DTOs.
pub fn variant_map_to_json_map(map: &VariantMap) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::with_capacity(map.len());
    for (k, v) in map {
        out.insert(k.clone(), variant_to_json(v));
    }
    out
}

/// Converts active overlay `ExtensionTagStyleDto` entries into `brulion_markdown::TagStyles`
/// for HTML/PDF/DOCX exports (last declared style wins per normalized tag key).
pub fn overlay_tag_styles(styles: &[ExtensionTagStyleDto]) -> brulion_markdown::TagStyles {
    let mut out = brulion_markdown::TagStyles::new();
    for style in styles {
        if !style.fill && !style.bar {
            continue;
        }
        let key = brulion_extensions::appapi::tag_style_key(&style.tag);
        if key.is_empty() {
            continue;
        }
        out.insert(
            key,
            brulion_markdown::TagStyle::new(style.tint.clone(), style.fill, style.bar),
        );
    }
    out
}

/// Bridge `brulion_host::Clock` into `brulion_vault::VaultClock` for on-demand WASM host calls.
struct OverlayVaultClock {
    clock: Arc<dyn Clock>,
    time_zone: TimeZone,
}

impl VaultClock for OverlayVaultClock {
    fn now_ms(&self) -> i64 {
        self.clock.now_utc_ms()
    }

    fn time_zone(&self) -> TimeZone {
        self.time_zone.clone()
    }
}

/// Result of verifying and inspecting one enabled user WASM plugin note during overlay
/// collection, returned to `build_extensions_list` so `extensions.list` reads each companion
/// `.wasm` binary at most once.
pub(crate) struct InspectedWasmPlugin {
    pub trusted: bool,
    pub summary: Option<WasmInspectSummary>,
}

/// Cached list of indexed WASM plugin note paths inside special folders (`Plugins/`, `Wtyczki/`,
/// `Erweiterungen/`) for a specific mounted vault index snapshot.
struct WasmPluginCandidatesCache {
    vault_root: String,
    index_serial: u64,
    index_version: i64,
    paths: Vec<String>,
}

/// `Send + Sync` extension runtime cache owned directly by `AppShell`.
pub struct ExtensionRuntimeState {
    wasmi_engine: WasmiEngine,
    module_cache: HashMap<(String, String), WasmiModule>,
    inspect_cache: HashMap<(String, String, String), WasmInspectSummary>,
    host_overlay: Option<ExtensionAppOverlayDto>,
    wasm_plugin_candidates: Option<WasmPluginCandidatesCache>,
    revision: u64,
    overlay_vault_scans: u64,
}

impl Default for ExtensionRuntimeState {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionRuntimeState {
    pub fn new() -> Self {
        Self {
            wasmi_engine: new_wasmi_engine(),
            module_cache: HashMap::new(),
            inspect_cache: HashMap::new(),
            host_overlay: None,
            wasm_plugin_candidates: None,
            revision: 1,
            overlay_vault_scans: 0,
        }
    }

    pub fn compiled_module_count(&self) -> usize {
        self.module_cache.len()
    }

    pub fn overlay_vault_scans(&self) -> u64 {
        self.overlay_vault_scans
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn wasmi_engine(&self) -> &WasmiEngine {
        &self.wasmi_engine
    }

    pub fn host_overlay(&self) -> Option<&ExtensionAppOverlayDto> {
        self.host_overlay.as_ref()
    }

    pub fn bump_revision(&mut self) -> u64 {
        self.revision = self.revision.wrapping_add(1).max(1);
        self.revision
    }

    pub fn clear_vault_caches(&mut self) {
        self.inspect_cache.clear();
        self.host_overlay = None;
        self.wasm_plugin_candidates = None;
        self.bump_revision();
    }

    /// Merge/replace an external host overlay (e.g. Desktop Luau VM `brulion.app.*` declarations).
    pub fn set_host_overlay(&mut self, overlay: Option<ExtensionAppOverlayDto>) -> u64 {
        self.host_overlay = overlay;
        self.bump_revision()
    }

    /// Whether `overlay` is what the host told last.
    pub fn has_host_overlay(&self, overlay: Option<&ExtensionAppOverlayDto>) -> bool {
        self.host_overlay.as_ref() == overlay
    }

    /// The commands `id` offers as the host's Luau VM registered them; `None` when that VM does
    /// not run it (another engine does, or nothing).
    pub fn host_commands(&self, id: &str) -> Option<Vec<ExtensionCommandRef>> {
        let overlay = self.host_overlay.as_ref()?;
        overlay.running.iter().any(|r| r == id).then(|| {
            overlay
                .commands
                .iter()
                .filter(|c| c.extension == id)
                .map(palette_command_ref)
                .collect()
        })
    }

    pub fn compile_or_cached(
        &mut self,
        id: &str,
        hash: &str,
        bytes: &[u8],
    ) -> Result<WasmiModule, String> {
        let key = (id.to_string(), hash.to_string());
        if let Some(module) = self.module_cache.get(&key) {
            return Ok(module.clone());
        }
        let module = compile_module(&self.wasmi_engine, id, bytes)?;
        // Cap cache size so pathological vaults cannot grow memory unboundedly.
        if self.module_cache.len() >= 64 {
            self.module_cache.clear();
        }
        self.module_cache.insert(key, module.clone());
        Ok(module)
    }

    pub fn inspect_wasm_cached(
        &mut self,
        id: &str,
        name: &str,
        hash: &str,
        permissions: &[String],
        bytes: &[u8],
        lang: UiLanguage,
    ) -> Result<WasmInspectSummary, String> {
        let lang_code = lang_code_of(lang);
        let perm_key = permissions.join(",");
        let cache_key = (
            id.to_string(),
            format!("{hash}:{perm_key}"),
            lang_code.to_string(),
        );
        if let Some(summary) = self.inspect_cache.get(&cache_key) {
            return Ok(summary.clone());
        }
        let module = self.compile_or_cached(id, hash, bytes)?;
        let summary =
            inspect_wasm_compiled(&self.wasmi_engine, id, name, permissions, module, lang_code)?;
        if self.inspect_cache.len() >= 128 {
            self.inspect_cache.clear();
        }
        self.inspect_cache.insert(cache_key, summary.clone());
        Ok(summary)
    }

    /// Inspect commands, views & declared settings of a built-in WASM plugin (cached by plugin
    /// ID + language).
    pub fn inspect_builtin_wasm(
        &mut self,
        builtin_id: &str,
        lang: UiLanguage,
    ) -> Option<WasmInspectSummary> {
        let wp = builtin_wasm_plugin(builtin_id)?;
        let title = builtin_extension_title(builtin_id, lang);
        let hash = builtin_module_hash(builtin_id, &wp);
        self.inspect_wasm_cached(builtin_id, &title, &hash, &wp.permissions, &wp.bytes, lang)
            .ok()
    }

    /// Resolve the list of indexed WASM plugin note paths inside `Plugins/` / `Wtyczki/` /
    /// `Erweiterungen/`, caching per mounted vault index `(root, serial, version)` and advancing
    /// incrementally via `VaultIndex::changes_since` when only non-plugin notes changed.
    fn cached_wasm_plugin_paths(&mut self, root: &str, idx: &VaultIndex) -> Vec<String> {
        let serial = idx.serial();
        let version = idx.version();
        if let Some(cache) = self.wasm_plugin_candidates.as_mut()
            && cache.vault_root == root
            && cache.index_serial == serial
        {
            if cache.index_version == version {
                return cache.paths.clone();
            }
            let changes = idx.changes_since(cache.index_version);
            if changes.complete
                && !changes
                    .notes
                    .iter()
                    .any(|p| is_wasm_plugin_folder(p.as_ref()))
            {
                cache.index_version = version;
                return cache.paths.clone();
            }
        }

        self.overlay_vault_scans += 1;
        let mut found = Vec::new();
        for path in idx.paths().iter() {
            let rel = path.as_ref();
            if !is_wasm_plugin_folder(rel) {
                continue;
            }
            let Some(note) = idx.note(rel) else {
                continue;
            };
            let content_arc = idx.content(rel);
            let content = content_arc.as_deref().unwrap_or("");
            if is_wasm_plugin_page(rel, note, content) {
                found.push(rel.to_string());
            }
        }
        self.wasm_plugin_candidates = Some(WasmPluginCandidatesCache {
            vault_root: root.to_string(),
            index_serial: serial,
            index_version: version,
            paths: found.clone(),
        });
        found
    }

    /// Collect the merged `ExtensionAppOverlayDto` from all enabled AND approved user WASM plugins
    /// in the active vault, layered with any host (Desktop Luau) overlay.
    #[allow(clippy::too_many_arguments)]
    pub fn collect_overlay(
        &mut self,
        fs: &dyn VaultFs,
        vault_root: Option<&str>,
        _vault: Option<&mut Vault>,
        index: Option<&VaultIndex>,
        enabled_map: &HashMap<String, bool>,
        lang: UiLanguage,
        dark: bool,
    ) -> ExtensionAppOverlayDto {
        self.collect_overlay_with_inspected(fs, vault_root, index, enabled_map, lang, dark)
            .0
    }

    /// Collect the merged `ExtensionAppOverlayDto` together with per-note approval/inspection
    /// results so `build_extensions_list` can reuse them without re-reading companion `.wasm`
    /// binaries.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn collect_overlay_with_inspected(
        &mut self,
        fs: &dyn VaultFs,
        vault_root: Option<&str>,
        index: Option<&VaultIndex>,
        enabled_map: &HashMap<String, bool>,
        lang: UiLanguage,
        dark: bool,
    ) -> (ExtensionAppOverlayDto, HashMap<String, InspectedWasmPlugin>) {
        let mut out = ExtensionAppOverlayDto {
            revision: self.revision,
            ..ExtensionAppOverlayDto::default()
        };
        let mut inspected: HashMap<String, InspectedWasmPlugin> = HashMap::new();

        if let (Some(root), Some(idx)) = (vault_root, index) {
            let candidate_paths = self.cached_wasm_plugin_paths(root, idx);
            for rel in &candidate_paths {
                let rel = rel.as_str();
                let ext_id = format!("wasm:{rel}");
                if !is_extension_enabled_for_vault(enabled_map, Some(root), &ext_id, Some(idx)) {
                    continue;
                }
                let ExtensionApproval::Approved(approved) =
                    verify_extension_approval(fs, root, rel, Some(idx))
                else {
                    inspected.insert(
                        rel.to_string(),
                        InspectedWasmPlugin {
                            trusted: false,
                            summary: None,
                        },
                    );
                    continue;
                };
                let Ok((wp, bytes, hash)) = approved.into_verified_wasm() else {
                    inspected.insert(
                        rel.to_string(),
                        InspectedWasmPlugin {
                            trusted: true,
                            summary: None,
                        },
                    );
                    continue;
                };
                let Ok(summary) = self.inspect_wasm_cached(
                    &ext_id,
                    &wp.title,
                    &hash,
                    &wp.permissions,
                    &bytes,
                    lang,
                ) else {
                    inspected.insert(
                        rel.to_string(),
                        InspectedWasmPlugin {
                            trusted: true,
                            summary: None,
                        },
                    );
                    continue;
                };
                inspected.insert(
                    rel.to_string(),
                    InspectedWasmPlugin {
                        trusted: true,
                        summary: Some(summary.clone()),
                    },
                );

                out.commands
                    .extend(palette_commands(&ext_id, &wp.title, &summary.commands));

                for view in &summary.views {
                    out.destinations.push(ExtensionDestinationDto {
                        extension: ext_id.clone(),
                        extension_title: one_line_label(&wp.title, &ext_id),
                        view_id: view.name.clone(),
                        label: one_line_label(&view.label, &wp.title),
                        icon: if view.icon.is_empty() {
                            "puzzle".to_string()
                        } else {
                            view.icon.clone()
                        },
                    });
                }

                for contrib in &summary.contributions {
                    out.contributions
                        .push(contribution_to_dto(&ext_id, &wp.title, 1, contrib));
                }

                for dec in &summary.decorators {
                    if is_protected_slot(&dec.slot) {
                        continue;
                    }
                    out.decorators
                        .push(decorator_to_dto(&ext_id, &wp.title, 1, dec));
                }

                for theme_info in &summary.themes {
                    for (k, v) in theme_layer_css_variables(&theme_info.layer, dark) {
                        out.theme_var_owners.insert(k.clone(), ext_id.clone());
                        out.theme_vars.insert(k, v);
                    }
                }

                for rule in &summary.input_rules {
                    out.input_rules.push(ExtensionInputRuleDto {
                        extension: ext_id.clone(),
                        r#match: rule.match_text.clone(),
                        replace: rule.replace.clone(),
                        word: rule.word,
                    });
                }

                for style in &summary.tag_styles {
                    out.tag_styles.push(ExtensionTagStyleDto {
                        extension: ext_id.clone(),
                        tag: style.tag.clone(),
                        tint: style.tint.clone(),
                        fill: style.fill,
                        bar: style.bar,
                    });
                }

                for rep in &summary.view_replacements {
                    let norm = normalize_replaceable_view_id(&rep.builtin);
                    if matches!(norm, "settings" | "extensions") {
                        continue;
                    }
                    out.view_replacements.retain(|existing| {
                        normalize_replaceable_view_id(&existing.builtin) != norm
                    });
                    out.view_replacements.push(ExtensionViewReplacementDto {
                        extension: ext_id.clone(),
                        extension_title: wp.title.clone(),
                        builtin: rep.builtin.clone(),
                        view: rep.view.clone(),
                        params: variant_map_to_json_map(&rep.params),
                    });
                }
            }
        }

        if let Some(host_ov) = &self.host_overlay {
            // What the VM told may be older than the switches and the files are now: an extension
            // switched off, or changed since it was approved, gives nothing until the VM followed.
            let runnable: HashSet<&str> = host_ov
                .contributions
                .iter()
                .map(|c| c.extension.as_str())
                .chain(host_ov.decorators.iter().map(|d| d.extension.as_str()))
                .chain(host_ov.theme_var_owners.values().map(String::as_str))
                .chain(host_ov.input_rules.iter().map(|r| r.extension.as_str()))
                .chain(host_ov.tag_styles.iter().map(|s| s.extension.as_str()))
                .chain(
                    host_ov
                        .view_replacements
                        .iter()
                        .map(|r| r.extension.as_str()),
                )
                .chain(host_ov.destinations.iter().map(|d| d.extension.as_str()))
                .chain(host_ov.commands.iter().map(|c| c.extension.as_str()))
                .collect::<HashSet<&str>>()
                .into_iter()
                .filter(|ext| {
                    host_ov.live.iter().any(|id| id == ext)
                        || (is_extension_enabled_for_vault(enabled_map, vault_root, ext, index)
                            && (is_builtin_extension_id(ext)
                                || ext
                                    .strip_prefix("wasm:")
                                    .and_then(|rel| inspected.get(rel))
                                    .map(|entry| entry.trusted)
                                    .unwrap_or_else(|| {
                                        vault_root.is_some_and(|root| {
                                            is_extension_approved(fs, root, ext, index)
                                        })
                                    })))
                })
                .collect();
            let may_run = |ext: &str| runnable.contains(ext);

            for contrib in &host_ov.contributions {
                if !may_run(&contrib.extension) {
                    continue;
                }
                if let Some(existing) = out
                    .contributions
                    .iter_mut()
                    .find(|e| e.extension == contrib.extension && e.id == contrib.id)
                {
                    *existing = contrib.clone();
                } else {
                    out.contributions.push(contrib.clone());
                }
            }
            for dec in &host_ov.decorators {
                if is_protected_slot(&dec.slot) || !may_run(&dec.extension) {
                    continue;
                }
                if let Some(existing) = out
                    .decorators
                    .iter_mut()
                    .find(|e| e.extension == dec.extension && e.id == dec.id)
                {
                    *existing = dec.clone();
                } else {
                    out.decorators.push(dec.clone());
                }
            }
            for (k, v) in &host_ov.theme_vars {
                let allowed = if let Some(owner) = host_ov.theme_var_owners.get(k) {
                    may_run(owner)
                } else {
                    let mut owners = host_ov
                        .contributions
                        .iter()
                        .map(|c| c.extension.as_str())
                        .chain(host_ov.decorators.iter().map(|d| d.extension.as_str()))
                        .chain(host_ov.input_rules.iter().map(|r| r.extension.as_str()))
                        .chain(host_ov.tag_styles.iter().map(|s| s.extension.as_str()))
                        .chain(
                            host_ov
                                .view_replacements
                                .iter()
                                .map(|r| r.extension.as_str()),
                        )
                        .chain(host_ov.destinations.iter().map(|d| d.extension.as_str()))
                        .peekable();
                    owners.peek().is_some() && owners.all(may_run)
                };
                if allowed {
                    if let Some(owner) = host_ov.theme_var_owners.get(k) {
                        out.theme_var_owners.insert(k.clone(), owner.clone());
                    }
                    out.theme_vars.insert(k.clone(), v.clone());
                }
            }
            for rule in &host_ov.input_rules {
                if !may_run(&rule.extension) {
                    continue;
                }
                if !out.input_rules.iter().any(|e| {
                    e.extension == rule.extension
                        && e.r#match == rule.r#match
                        && e.replace == rule.replace
                        && e.word == rule.word
                }) {
                    out.input_rules.push(rule.clone());
                }
            }
            for style in &host_ov.tag_styles {
                if !may_run(&style.extension) {
                    continue;
                }
                if !out
                    .tag_styles
                    .iter()
                    .any(|e| e.extension == style.extension && e.tag == style.tag)
                {
                    out.tag_styles.push(style.clone());
                }
            }
            for rep in &host_ov.view_replacements {
                let norm = normalize_replaceable_view_id(&rep.builtin);
                if !matches!(norm, "settings" | "extensions") && may_run(&rep.extension) {
                    out.view_replacements.retain(|existing| {
                        normalize_replaceable_view_id(&existing.builtin) != norm
                    });
                    out.view_replacements.push(rep.clone());
                }
            }
            for dest in &host_ov.destinations {
                if !may_run(&dest.extension) {
                    continue;
                }
                if !out
                    .destinations
                    .iter()
                    .any(|e| e.extension == dest.extension && e.view_id == dest.view_id)
                {
                    out.destinations.push(dest.clone());
                }
            }
            // (The built-ins' own commands are in `ExtensionSummary::commands`.)
            for cmd in &host_ov.commands {
                if is_builtin_extension_id(&cmd.extension) || !may_run(&cmd.extension) {
                    continue;
                }
                if !out
                    .commands
                    .iter()
                    .any(|e| e.extension == cmd.extension && e.command_id == cmd.command_id)
                {
                    out.commands.push(cmd.clone());
                }
            }
            out.live.clone_from(&host_ov.live);
            out.replaced.clone_from(&host_ov.replaced);
            out.runtime_plugins.clone_from(&host_ov.runtime_plugins);
        }

        (out, inspected)
    }

    /// Execute a real compiled WASM plugin's `view` (and optional `action`) over the open vault,
    /// returning the rendered `ExtNodeDto` JSON tree + any vault writes performed.
    ///
    /// Works identically for built-in embedded WASM plugins (`silownia`, `nawyki`, `fiszki`,
    /// `asystent`) AND approved+enabled user `wasm:<rel_path>` plugins on BOTH Desktop and Browser
    /// WASM!
    #[allow(clippy::too_many_arguments)]
    pub fn render_wasm_view(
        &mut self,
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn Clock>,
        time_zone: TimeZone,
        vault_root: &str,
        vault: &mut Vault,
        index: &mut VaultIndex,
        enabled_map: &HashMap<String, bool>,
        params: &ExtensionSandboxRenderViewParams,
        lang: UiLanguage,
    ) -> Option<(ExtensionSandboxRenderViewResult, bool)> {
        let raw_id = params.extension_id.trim();
        let cid = canonical_extension_id(raw_id);
        let lang_code = lang_code_of(lang);

        // Resolve either a built-in WASM binary or an approved user `wasm:<path>` plugin note.
        let (resolved_id, display_title, hash, permissions, wasm_bytes, bundled_data) =
            if let Some(wp) = builtin_wasm_plugin(cid) {
                if !is_extension_enabled_for_vault(enabled_map, Some(vault_root), cid, Some(index))
                {
                    return None;
                }
                let h = builtin_module_hash(cid, &wp);
                let title = builtin_extension_title(cid, lang);
                let data = if wp.data.is_empty() {
                    builtin_extension(cid).data
                } else {
                    wp.data
                };
                let mut perms = wp.permissions;
                if !perms.iter().any(|p| p == "app") {
                    perms.push("app".to_string());
                }
                (cid.to_string(), title, h, perms, wp.bytes, data)
            } else {
                let rel_path = raw_id.strip_prefix("wasm:")?;
                let full_id = format!("wasm:{rel_path}");
                if !is_extension_enabled_for_vault(
                    enabled_map,
                    Some(vault_root),
                    &full_id,
                    Some(index),
                ) {
                    return None;
                }
                let approved =
                    match verify_extension_approval(fs.as_ref(), vault_root, rel_path, Some(index))
                    {
                        ExtensionApproval::Approved(approved) => approved,
                        ExtensionApproval::NotApproved => {
                            let msg = match lang {
                                UiLanguage::Pl => {
                                    "Wtyczka wymaga zatwierdzenia przed uruchomieniem.".to_string()
                                }
                                UiLanguage::De => {
                                    "Plugin muss vor der Ausführung genehmigt werden.".to_string()
                                }
                                UiLanguage::En => {
                                    "Plugin requires approval before running.".to_string()
                                }
                            };
                            return Some((
                                ExtensionSandboxRenderViewResult {
                                    ok: false,
                                    extension_id: full_id,
                                    view_id: params
                                        .view_id
                                        .clone()
                                        .unwrap_or_else(|| "main".to_string()),
                                    title: rel_path.to_string(),
                                    runtime: "wasm".to_string(),
                                    generation: 0,
                                    root: json!({
                                        "type": "alert",
                                        "title": rel_path,
                                        "text": msg,
                                        "tone": "warning"
                                    }),
                                    logs: Vec::new(),
                                    duration_ms: 0,
                                    message: Some(msg.clone()),
                                    error: Some(msg),
                                    question: None,
                                },
                                false,
                            ));
                        }
                        ExtensionApproval::Blocked(err) => {
                            return Some((
                                error_view_result(
                                    &full_id,
                                    params.view_id.as_deref(),
                                    rel_path,
                                    err,
                                ),
                                false,
                            ));
                        }
                    };
                let (wp, bytes, h) = match approved.into_verified_wasm() {
                    Ok(verified) => verified,
                    Err(err) => {
                        return Some((
                            error_view_result(&full_id, params.view_id.as_deref(), rel_path, err),
                            false,
                        ));
                    }
                };
                (full_id, wp.title, h, wp.permissions, bytes, BTreeMap::new())
            };

        let module = match self.compile_or_cached(&resolved_id, &hash, &wasm_bytes) {
            Ok(m) => m,
            Err(err) => {
                return Some((
                    error_view_result(&resolved_id, params.view_id.as_deref(), &display_title, err),
                    false,
                ));
            }
        };

        let now_local = clock.now_local();
        // The plugin's host writes the open notebook's own history and store.
        let state_dir = vault.device_state_path().to_string();
        let mut host_vault = Vault::new(
            vault_root,
            &state_dir,
            Arc::clone(&fs),
            Arc::new(OverlayVaultClock {
                clock: Arc::clone(&clock),
                time_zone,
            }),
        );
        if let Err(err) = host_vault.open() {
            return Some((
                error_view_result(
                    &resolved_id,
                    params.view_id.as_deref(),
                    &display_title,
                    err.to_string(),
                ),
                false,
            ));
        }
        let host_index = build_index(&mut host_vault);
        let requested_action = params
            .action
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty());
        let has_write_permission = permissions.iter().any(|p| p == "write");
        let has_app_permission = permissions.iter().any(|p| p == "app");
        let allow_writes = requested_action.is_some() && has_write_permission;
        let allow_app_writes = requested_action.is_some() && has_app_permission;

        let rc_vault = Rc::new(RefCell::new(host_vault));
        let rc_index = Rc::new(RefCell::new(host_index));
        let options = HostOptions {
            now: Some(Rc::new(move || now_local)),
            language: lang_code.to_string(),
            ui_language: lang_code.to_string(),
            dry_run: !allow_writes,
            update_index: true,
            ..HostOptions::default()
        };
        let host = Rc::new(RefCell::new(NotebookHost::new(
            Rc::clone(&rc_vault),
            Rc::clone(&rc_index),
            options,
        )));
        let logs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let written_paths: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let config_mutated: Rc<RefCell<bool>> = Rc::new(RefCell::new(false));
        let active_view_id: Rc<RefCell<String>> = Rc::new(RefCell::new(
            params.view_id.clone().unwrap_or_else(|| "main".to_string()),
        ));
        {
            let logs_ref = logs.clone();
            let written_ref = written_paths.clone();
            let app_lang = lang_code.to_string();
            let app_vault = Rc::clone(&rc_vault);
            let app_index = Rc::clone(&rc_index);
            let app_ext_id = resolved_id.clone();
            let app_view_id = Rc::clone(&active_view_id);
            let app_cfg_mutated = Rc::clone(&config_mutated);
            let mut host_mut = host.borrow_mut();
            host_mut.on_log = Some(Box::new(move |_, msg| {
                logs_ref.borrow_mut().push(msg.to_string());
            }));
            host_mut.on_written = Some(Box::new(move |_, path| {
                written_ref.borrow_mut().push(path.to_string());
            }));
            host_mut.on_app = Some(Box::new(move |_, operation, args| {
                let current_view = app_view_id.borrow().clone();
                handle_overlay_app_operation(
                    &app_vault,
                    &app_index,
                    &app_lang,
                    &app_ext_id,
                    &current_view,
                    allow_app_writes,
                    &app_cfg_mutated,
                    operation,
                    args,
                )
            }));
        }

        let engine = WasmEngine::new();
        if let Err(err) = engine.start_with_engine(
            self.wasmi_engine.clone(),
            host.clone(),
            WasmLimits::default(),
        ) {
            return Some((
                error_view_result(&resolved_id, params.view_id.as_deref(), &display_title, err),
                false,
            ));
        }

        let mut plugin = WasmPlugin::new(&resolved_id, Vec::new()).permissions(permissions);
        plugin.name = display_title.clone();
        plugin.data = bundled_data;
        let loaded = engine.load_compiled(&plugin, module);
        if !loaded.ok() {
            return Some((
                error_view_result(
                    &resolved_id,
                    params.view_id.as_deref(),
                    &display_title,
                    loaded.error,
                ),
                false,
            ));
        }

        let declared_views = engine.views();
        let requested_view = params
            .view_id
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty() && *v != "main");
        let chosen_view = requested_view
            .and_then(|req| {
                declared_views
                    .iter()
                    .find(|v| v.name == req)
                    .map(|v| v.name.clone())
            })
            .or_else(|| declared_views.first().map(|v| v.name.clone()))
            .unwrap_or_else(|| "main".to_string());
        *active_view_id.borrow_mut() = chosen_view.clone();

        let mut payload_map = json_to_variant_map_opt(params.payload.as_ref());
        let mut action_message = String::new();
        let mut action_error: Option<String> = None;

        if let Some(action_id) = requested_action {
            let act_res = engine.act(&resolved_id, &chosen_view, action_id, &payload_map);
            if !act_res.ok() {
                action_error = Some(if act_res.error.is_empty() {
                    format!("Action '{action_id}' failed ({})", act_res.status.name())
                } else {
                    act_res.error
                });
            } else if let Variant::String(s) = &act_res.value
                && !s.is_empty()
            {
                action_message = s.clone();
            }
            payload_map.clear();
        }

        let render_res = engine.render(&resolved_id, &chosen_view, &payload_map);

        // Sync vault mutations produced by an authorized action into the active Vault & Index.
        // Pure read-only renders (`!allow_writes && !allow_app_writes`) NEVER mutate the vault.
        let mut mutated = false;
        if *config_mutated.borrow() && allow_app_writes {
            let updated_cfg = rc_vault.borrow().config().clone();
            if vault.save_config(&updated_cfg) {
                index.set_config(brulion_notebook::dialect_config(&updated_cfg));
                mutated = true;
            }
        }
        if allow_writes {
            let mut seen = std::collections::HashSet::new();
            for path in written_paths.borrow().iter() {
                if !seen.insert(path.clone()) {
                    continue;
                }
                if let Some(after) = rc_vault.borrow_mut().read_text(path)
                    && vault.write_text(path, &after, ChangeSource::User)
                {
                    mutated = true;
                }
            }
        }
        if mutated {
            sync_vault_events(vault, index);
        }

        let plugin_generation = self
            .host_overlay
            .as_ref()
            .and_then(|ov| ov.runtime_plugins.iter().find(|p| p.id == resolved_id))
            .map(|p| p.generation)
            .unwrap_or(1);

        let captured_logs = logs.borrow().clone();
        if !render_res.ok() {
            let err_text = if render_res.error.is_empty() {
                format!("Render failed ({})", render_res.status.name())
            } else {
                render_res.error
            };
            return Some((
                ExtensionSandboxRenderViewResult {
                    ok: false,
                    extension_id: resolved_id,
                    view_id: chosen_view,
                    title: display_title,
                    runtime: "wasm".to_string(),
                    generation: plugin_generation,
                    root: json!({
                        "type": "alert",
                        "title": "Error",
                        "text": err_text,
                        "tone": "danger"
                    }),
                    logs: captured_logs,
                    duration_ms: 1,
                    message: Some(err_text.clone()),
                    error: Some(err_text),
                    question: None,
                },
                mutated,
            ));
        }

        let root_json = match &render_res.value {
            Variant::Map(map) => {
                let lines = viewtree::parse_view(map);
                if lines.is_empty() {
                    variant_to_json(&render_res.value)
                } else {
                    view_lines_to_json(&lines)
                }
            }
            other => json!({
                "type": "text",
                "text": other.to_qstring(),
                "icon": "",
                "tone": "",
                "muted": false
            }),
        };

        Some((
            ExtensionSandboxRenderViewResult {
                ok: action_error.is_none(),
                extension_id: resolved_id,
                view_id: chosen_view,
                title: display_title,
                runtime: "wasm".to_string(),
                generation: plugin_generation,
                root: root_json,
                logs: captured_logs,
                duration_ms: 1,
                message: (!action_message.is_empty()).then_some(action_message),
                error: action_error,
                question: None,
            },
            mutated,
        ))
    }

    /// Evaluates a real WASM macro (`{{ext:id/name args}}`) in `wasmi`, read-only (`dry_run: true`).
    #[allow(clippy::too_many_arguments)]
    pub fn eval_wasm_macro(
        &mut self,
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn Clock>,
        time_zone: TimeZone,
        vault_root: &str,
        vault: &Vault,
        index: &VaultIndex,
        enabled_map: &HashMap<String, bool>,
        extension_id: &str,
        macro_name: &str,
        arguments: &str,
        page_path: Option<&str>,
        page_title: Option<&str>,
        lang: UiLanguage,
    ) -> WasmEvalOutcome {
        let ctx = build_wasm_macro_context(arguments, page_path, page_title, vault, index);
        self.eval_wasm_entry(
            fs,
            clock,
            time_zone,
            vault_root,
            vault,
            index,
            enabled_map,
            extension_id,
            macro_name,
            ctx,
            true,
            lang,
        )
    }

    /// Evaluates a real WASM template variable (`{{ext/name args}}`) in `wasmi`, read-only.
    #[allow(clippy::too_many_arguments)]
    pub fn eval_wasm_variable(
        &mut self,
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn Clock>,
        time_zone: TimeZone,
        vault_root: &str,
        vault: &Vault,
        index: &VaultIndex,
        enabled_map: &HashMap<String, bool>,
        extension_id: &str,
        variable_name: &str,
        arguments: &str,
        page_path: Option<&str>,
        page_title: Option<&str>,
        date: Option<DateTime>,
        template_path: Option<&str>,
        lang: UiLanguage,
    ) -> WasmEvalOutcome {
        let mut ctx = build_wasm_macro_context(arguments, page_path, page_title, vault, index);
        if let Some(dt) = date {
            ctx.insert("date".into(), vtext(iso_date(dt.date())));
        }
        if let Some(tpl) = template_path.filter(|s| !s.trim().is_empty()) {
            ctx.insert("template".into(), vtext(tpl));
        }
        self.eval_wasm_entry(
            fs,
            clock,
            time_zone,
            vault_root,
            vault,
            index,
            enabled_map,
            extension_id,
            variable_name,
            ctx,
            false,
            lang,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_wasm_entry(
        &mut self,
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn Clock>,
        time_zone: TimeZone,
        vault_root: &str,
        vault: &Vault,
        index: &VaultIndex,
        enabled_map: &HashMap<String, bool>,
        extension_id: &str,
        entry_name: &str,
        ctx: VariantMap,
        is_macro: bool,
        lang: UiLanguage,
    ) -> WasmEvalOutcome {
        let raw_id = extension_id.trim();
        let cid = canonical_extension_id(raw_id);
        let lang_code = lang_code_of(lang);

        let (resolved_id, display_title, hash, permissions, wasm_bytes, bundled_data, is_builtin) =
            if let Some(wp) = builtin_wasm_plugin(cid) {
                let title = builtin_extension_title(cid, lang);
                if !is_extension_enabled_for_vault(enabled_map, Some(vault_root), cid, Some(index))
                {
                    return WasmEvalOutcome::Disabled {
                        id: cid.to_string(),
                        title,
                        built_in: true,
                    };
                }
                let h = builtin_module_hash(cid, &wp);
                let data = if wp.data.is_empty() {
                    builtin_extension(cid).data
                } else {
                    wp.data
                };
                (
                    cid.to_string(),
                    title,
                    h,
                    wp.permissions,
                    wp.bytes,
                    data,
                    true,
                )
            } else {
                let rel_opt = raw_id.strip_prefix("wasm:").map(str::to_owned).or_else(|| {
                    index.paths().iter().find_map(|p| {
                        let rel = p.as_ref();
                        if !is_wasm_plugin_folder(rel) {
                            return None;
                        }
                        let stem = vault_paths::page_title(rel);
                        (brulion_text::fold_key(stem) == brulion_text::fold_key(raw_id))
                            .then(|| rel.to_owned())
                    })
                });
                let Some(rel_path) = rel_opt else {
                    return WasmEvalOutcome::NotInstalled;
                };
                let full_id = format!("wasm:{rel_path}");
                if !is_extension_enabled_for_vault(
                    enabled_map,
                    Some(vault_root),
                    &full_id,
                    Some(index),
                ) {
                    return WasmEvalOutcome::Disabled {
                        id: full_id,
                        title: vault_paths::page_title(&rel_path).to_string(),
                        built_in: false,
                    };
                }
                match verify_extension_approval(fs.as_ref(), vault_root, &rel_path, Some(index)) {
                    ExtensionApproval::Approved(approved) => match approved.into_verified_wasm() {
                        Ok((wp, bytes, h)) => (
                            full_id,
                            wp.title,
                            h,
                            wp.permissions,
                            bytes,
                            BTreeMap::new(),
                            false,
                        ),
                        Err(err) => {
                            return WasmEvalOutcome::Error {
                                id: full_id,
                                title: vault_paths::page_title(&rel_path).to_string(),
                                built_in: false,
                                message: err,
                            };
                        }
                    },
                    ExtensionApproval::NotApproved => {
                        return WasmEvalOutcome::NotApproved {
                            id: full_id,
                            title: vault_paths::page_title(&rel_path).to_string(),
                            path: rel_path,
                        };
                    }
                    ExtensionApproval::Blocked(err) => {
                        return WasmEvalOutcome::Error {
                            id: full_id,
                            title: vault_paths::page_title(&rel_path).to_string(),
                            built_in: false,
                            message: err,
                        };
                    }
                }
            };

        let module = match self.compile_or_cached(&resolved_id, &hash, &wasm_bytes) {
            Ok(m) => m,
            Err(err) => {
                return WasmEvalOutcome::Error {
                    id: resolved_id,
                    title: display_title,
                    built_in: is_builtin,
                    message: err,
                };
            }
        };

        let now_local = clock.now_local();
        let mut host_vault = Vault::new(
            vault.root_path(),
            "",
            fs,
            Arc::new(OverlayVaultClock { clock, time_zone }),
        );
        if let Err(err) = host_vault.open() {
            return WasmEvalOutcome::Error {
                id: resolved_id,
                title: display_title,
                built_in: is_builtin,
                message: err,
            };
        }
        let host_index = build_index(&mut host_vault);
        let host = Rc::new(RefCell::new(NotebookHost::new(
            Rc::new(RefCell::new(host_vault)),
            Rc::new(RefCell::new(host_index)),
            HostOptions {
                now: Some(Rc::new(move || now_local)),
                language: lang_code.to_string(),
                ui_language: lang_code.to_string(),
                dry_run: true,
                update_index: false,
                ..HostOptions::default()
            },
        )));

        let engine = WasmEngine::new();
        if let Err(err) =
            engine.start_with_engine(self.wasmi_engine.clone(), host, WasmLimits::default())
        {
            return WasmEvalOutcome::Error {
                id: resolved_id,
                title: display_title,
                built_in: is_builtin,
                message: err,
            };
        }
        let mut plugin = WasmPlugin::new(&resolved_id, Vec::new()).permissions(permissions);
        plugin.name = display_title.clone();
        plugin.data = bundled_data;
        let loaded = engine.load_compiled(&plugin, module);
        if !loaded.ok() {
            return WasmEvalOutcome::Error {
                id: resolved_id,
                title: display_title,
                built_in: is_builtin,
                message: loaded.error,
            };
        }

        let res = if is_macro {
            engine.run_macro(&resolved_id, entry_name, &ctx, None)
        } else {
            engine.run_variable(&resolved_id, entry_name, &ctx, None)
        };
        if res.status == Status::NotFound {
            return WasmEvalOutcome::UnknownEntry {
                id: resolved_id,
                title: display_title,
                built_in: is_builtin,
            };
        }
        if !res.ok() {
            return WasmEvalOutcome::Error {
                id: resolved_id,
                title: display_title,
                built_in: is_builtin,
                message: if res.error.is_empty() {
                    format!("Evaluation failed ({})", res.status.name())
                } else {
                    res.error
                },
            };
        }

        let comma = decimal_comma(lang.to_dates_locale());
        if is_macro {
            let view = macro_view_from(&res.value, comma);
            if view.state != MacroViewState::Ok {
                return WasmEvalOutcome::Error {
                    id: resolved_id,
                    title: display_title,
                    built_in: is_builtin,
                    message: view.message,
                };
            }
            let text = if view.pieces.is_empty() {
                "—".to_string()
            } else {
                view.pieces
                    .iter()
                    .map(|p| {
                        if p.text.is_empty() {
                            p.page.as_str()
                        } else {
                            p.text.as_str()
                        }
                    })
                    .collect::<String>()
            };
            WasmEvalOutcome::Ok {
                id: resolved_id,
                title: display_title,
                built_in: is_builtin,
                text,
            }
        } else {
            match variable_text_from(&res.value, comma) {
                Some(text) => WasmEvalOutcome::Ok {
                    id: resolved_id,
                    title: display_title,
                    built_in: is_builtin,
                    text,
                },
                None => WasmEvalOutcome::Error {
                    id: resolved_id,
                    title: display_title,
                    built_in: is_builtin,
                    message: "a template variable returns a text".to_string(),
                },
            }
        }
    }
}

/// Outcome of evaluating a WASM extension macro or template variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasmEvalOutcome {
    Ok {
        id: String,
        title: String,
        built_in: bool,
        text: String,
    },
    NotInstalled,
    UnknownEntry {
        id: String,
        title: String,
        built_in: bool,
    },
    Disabled {
        id: String,
        title: String,
        built_in: bool,
    },
    NotApproved {
        id: String,
        title: String,
        path: String,
    },
    Error {
        id: String,
        title: String,
        built_in: bool,
        message: String,
    },
}

fn build_wasm_macro_context(
    arguments: &str,
    page_path: Option<&str>,
    page_title: Option<&str>,
    vault: &Vault,
    index: &VaultIndex,
) -> VariantMap {
    let args: Vec<Variant> = macro_arguments(arguments)
        .into_iter()
        .map(Variant::String)
        .collect();
    let mut ctx = VariantMap::new();
    ctx.insert("args".into(), Variant::List(args));
    ctx.insert("text".into(), vtext(arguments.trim()));
    if let Some(p) = page_path.filter(|s| !s.trim().is_empty()) {
        let norm = vault_paths::normalize(p);
        ctx.insert("path".into(), vtext(&norm));
        let title = page_title
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| {
                index
                    .note(&norm)
                    .filter(|n| !n.title.is_empty())
                    .map(|n| n.title.clone())
            })
            .unwrap_or_else(|| vault_paths::page_title(&norm).to_string());
        ctx.insert("page".into(), vtext(title));
        if let Some(day) = journal_date_from_path(&norm, &dialect_config(vault.config())) {
            ctx.insert("date".into(), vtext(iso_date(day)));
        }
    } else if let Some(title) = page_title.filter(|s| !s.trim().is_empty()) {
        ctx.insert("page".into(), vtext(title));
    }
    ctx
}

/// The commands of a WASM plugin the lists offer, from what the plugin registers.
pub fn summary_commands_to_refs(summary: &WasmInspectSummary) -> Vec<ExtensionCommandRef> {
    summary
        .commands
        .iter()
        .filter(|c| c.is_offered())
        .take(MAX_PALETTE_COMMANDS)
        .map(|c| ExtensionCommandRef {
            id: c.name.clone(),
            title: one_line_label(&c.label, &c.name),
            description: None,
            key: suggested_key(&c.key),
        })
        .collect()
}

fn palette_command_ref(command: &ExtensionPaletteCommandDto) -> ExtensionCommandRef {
    ExtensionCommandRef {
        id: command.command_id.clone(),
        title: command.label.clone(),
        description: None,
        key: command.key.clone(),
    }
}

pub fn summary_views_to_refs(summary: &WasmInspectSummary) -> Vec<ExtensionViewRef> {
    summary
        .views
        .iter()
        .map(|v| ExtensionViewRef {
            id: v.name.clone(),
            title: if v.label.is_empty() {
                v.name.clone()
            } else {
                v.label.clone()
            },
            icon: (!v.icon.is_empty()).then(|| v.icon.clone()),
            panel: (!v.panel.is_empty()).then(|| v.panel.clone()),
        })
        .collect()
}

pub(crate) fn lang_code_of(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::Pl => "pl",
        UiLanguage::En => "en",
        UiLanguage::De => "de",
    }
}

fn contribution_to_dto(
    ext_id: &str,
    ext_title: &str,
    generation: u64,
    c: &Contribution,
) -> ExtensionContributionDto {
    let (action_kind, target) = if !c.command.is_empty() {
        (Some("command".to_string()), Some(c.command.clone()))
    } else if !c.view.is_empty() {
        (Some("view".to_string()), Some(c.view.clone()))
    } else if !c.page.is_empty() {
        (Some("page".to_string()), Some(c.page.clone()))
    } else if !c.run.is_empty() {
        (Some("run".to_string()), Some(c.run.clone()))
    } else if !c.insert.is_empty() {
        (Some("insert".to_string()), Some(c.insert.clone()))
    } else {
        (None, None)
    };
    ExtensionContributionDto {
        extension: ext_id.to_string(),
        extension_title: ext_title.to_string(),
        generation,
        id: c.id.clone(),
        slot: c.slot.clone(),
        label: c.label.clone(),
        icon: if c.icon.is_empty() {
            "puzzle".to_string()
        } else {
            c.icon.clone()
        },
        title: if c.tooltip.is_empty() {
            c.label.clone()
        } else {
            c.tooltip.clone()
        },
        action_kind,
        target,
        tone: (!c.tone.is_empty()).then(|| c.tone.clone()),
        order: Some(c.order.round() as i32),
    }
}

fn decorator_to_dto(
    ext_id: &str,
    ext_title: &str,
    generation: u64,
    d: &AppDecorator,
) -> ExtensionDecoratorDto {
    ExtensionDecoratorDto {
        extension: ext_id.to_string(),
        extension_title: one_line_label(ext_title, ext_id),
        generation,
        id: d.id.clone(),
        slot: d.slot.clone(),
        cardinality: parse_slot_cardinality(&d.cardinality),
        priority: d.priority,
        order: d.order,
        entry_key: d.entry_key.clone(),
        view: d.view.clone(),
        params: match &d.params {
            JsonValue::Object(map) => map.clone(),
            _ => serde_json::Map::new(),
        },
    }
}

fn error_view_result(
    ext_id: &str,
    view_id: Option<&str>,
    title: &str,
    err: String,
) -> ExtensionSandboxRenderViewResult {
    ExtensionSandboxRenderViewResult {
        ok: false,
        extension_id: ext_id.to_string(),
        view_id: view_id.unwrap_or("main").to_string(),
        title: title.to_string(),
        runtime: "wasm".to_string(),
        generation: 0,
        root: json!({
            "type": "alert",
            "title": title,
            "text": err,
            "tone": "danger"
        }),
        logs: Vec::new(),
        duration_ms: 0,
        message: Some(err.clone()),
        error: Some(err),
        question: None,
    }
}

fn json_to_variant_map_opt(val: Option<&JsonValue>) -> VariantMap {
    match val {
        Some(v) => brulion_wasm_plugins::json_to_variant_map(v).unwrap_or_default(),
        None => VariantMap::new(),
    }
}

fn variant_map_json(map: &VariantMap) -> JsonValue {
    let mut obj = serde_json::Map::with_capacity(map.len());
    for (k, v) in map {
        obj.insert(k.clone(), variant_to_json(v));
    }
    JsonValue::Object(obj)
}

// ---- Shared `viewtree::Line` -> `ExtNodeDto` JSON serializer -----------------------------------

fn convert_menu_item_json(item: &MenuItem) -> JsonValue {
    let target = match &item.target {
        Target::Action(action) => json!({
            "kind": "action",
            "actionId": action.name,
            "payload": variant_map_json(&action.args),
        }),
        Target::View(open) => json!({
            "kind": "view",
            "viewId": open.view,
            "params": variant_map_json(&open.params),
        }),
        Target::Command(cmd) => json!({
            "kind": "command",
            "commandId": cmd.command,
        }),
        Target::Page(page) => json!({
            "kind": "page",
            "page": page.page,
            "line": page.line,
        }),
        Target::Journal(journal) => json!({
            "kind": "journal",
            "date": journal.date,
        }),
    };
    json!({
        "label": item.label,
        "icon": viewtree::menu_icon(item),
        "target": target,
    })
}

fn convert_control_json(control: &Control) -> JsonValue {
    match control {
        Control::Check(c) => json!({
            "type": "checkbox",
            "label": c.label,
            "checked": c.state == CheckState::Done,
            "state": check_state_name(c.state),
            "actionId": c.action.name,
            "payload": variant_map_json(&c.action.args),
            "menu": c.menu.iter().map(convert_menu_item_json).collect::<Vec<_>>(),
        }),
        Control::Stepper(s) => json!({
            "type": "stepper",
            "value": s.value,
            "step": s.step,
            "unit": s.unit,
            "actionId": s.action.name,
            "payload": variant_map_json(&s.action.args),
        }),
        Control::Text(t) => json!({
            "type": "text",
            "text": t.text,
            "icon": t.icon,
            "tone": tone_name(t.tone),
            "muted": t.muted,
        }),
        Control::Link(l) => json!({
            "type": "link",
            "label": if l.label.is_empty() { &l.target.page } else { &l.label },
            "page": l.target.page,
            "line": l.target.line,
        }),
        Control::Button(b) => json!({
            "type": "button",
            "label": b.label,
            "actionId": b.action.name,
            "payload": variant_map_json(&b.action.args),
            "primary": b.look.primary,
            "tone": tone_name(b.look.tone),
            "icon": b.look.icon,
            "hint": b.look.hint,
            "key": b.look.key,
        }),
        Control::Open(o) => json!({
            "type": "openView",
            "label": o.label,
            "viewId": o.target.view,
            "params": variant_map_json(&o.target.params),
            "primary": o.look.primary,
            "tone": tone_name(o.look.tone),
            "icon": o.look.icon,
            "styled": o.styled,
        }),
        Control::Run(r) => json!({
            "type": "runCommand",
            "label": r.label,
            "commandId": r.target.command,
            "icon": r.icon,
        }),
        Control::MenuButton(m) => json!({
            "type": "menu",
            "label": m.label,
            "items": m.items.iter().map(convert_menu_item_json).collect::<Vec<_>>(),
        }),
        Control::Input(i) => json!({
            "type": "input",
            "label": i.label,
            "value": i.value,
            "placeholder": i.placeholder,
            "submit": i.submit,
            "multiline": i.multiline,
            "keep": i.keep,
            "actionId": i.action.name,
            "payload": variant_map_json(&i.action.args),
        }),
        Control::Select(s) => json!({
            "type": "select",
            "label": s.label,
            "selected": s.selected,
            "options": s.options.iter().map(|o| json!({
                "label": o.label,
                "value": variant_to_json(&o.value),
            })).collect::<Vec<_>>(),
            "actionId": s.action.name,
            "payload": variant_map_json(&s.action.args),
        }),
        Control::Slider(s) => json!({
            "type": "slider",
            "label": s.label,
            "value": s.value,
            "min": s.min,
            "max": s.max,
            "step": s.step,
            "unit": s.unit,
            "actionId": s.action.name,
            "payload": variant_map_json(&s.action.args),
        }),
        Control::DateField(d) => json!({
            "type": "date",
            "label": d.label,
            "value": d.value,
            "actionId": d.action.name,
            "payload": variant_map_json(&d.action.args),
        }),
        Control::Toggle(t) => json!({
            "type": "toggle",
            "label": t.label,
            "on": t.on,
            "actionId": t.action.name,
            "payload": variant_map_json(&t.action.args),
        }),
        Control::Progress(p) => json!({
            "type": "progress",
            "label": p.label,
            "value": p.value,
            "max": p.max,
            "tone": tone_name(p.tone),
        }),
    }
}

fn convert_single_line_json(content: &LineContent) -> JsonValue {
    match content {
        LineContent::Heading(h) => json!({ "type": "heading", "text": h.text, "level": 2 }),
        LineContent::Text(t) => json!({
            "type": "text",
            "text": t.text,
            "icon": t.icon,
            "tone": tone_name(t.tone),
            "muted": t.muted,
        }),
        LineContent::Empty(e) => json!({
            "type": "empty",
            "title": e.title,
            "text": e.text,
            "icon": e.icon,
        }),
        LineContent::Markdown(m) => json!({
            "type": "markdown",
            "text": m.text,
            "size": match m.size {
                TextSize::Normal => "normal",
                TextSize::Large => "large",
                TextSize::Small => "small",
            },
            "center": m.center,
            "muted": m.muted,
        }),
        LineContent::Stats(s) => json!({
            "type": "stats",
            "items": s.items.iter().map(|st| json!({
                "label": st.label,
                "value": st.value,
                "tone": tone_name(st.tone),
            })).collect::<Vec<_>>(),
        }),
        LineContent::Divider(_) => json!({ "type": "divider" }),
        LineContent::Link(l) => json!({
            "type": "link",
            "label": if l.label.is_empty() { &l.target.page } else { &l.label },
            "page": l.target.page,
            "line": l.target.line,
        }),
        LineContent::Button(b) => json!({
            "type": "button",
            "label": b.label,
            "actionId": b.action.name,
            "payload": variant_map_json(&b.action.args),
            "primary": b.look.primary,
            "tone": tone_name(b.look.tone),
            "icon": b.look.icon,
            "hint": b.look.hint,
            "key": b.look.key,
        }),
        LineContent::Open(o) => json!({
            "type": "openView",
            "label": o.label,
            "viewId": o.target.view,
            "params": variant_map_json(&o.target.params),
            "primary": o.look.primary,
            "tone": tone_name(o.look.tone),
            "icon": o.look.icon,
            "styled": o.styled,
        }),
        LineContent::Run(r) => json!({
            "type": "runCommand",
            "label": r.label,
            "commandId": r.target.command,
            "icon": r.icon,
        }),
        LineContent::MenuButton(m) => json!({
            "type": "menu",
            "label": m.label,
            "items": m.items.iter().map(convert_menu_item_json).collect::<Vec<_>>(),
        }),
        LineContent::Row(r) => json!({
            "type": "row",
            "bare": r.bare,
            "children": r.controls.iter().map(convert_control_json).collect::<Vec<_>>(),
        }),
        LineContent::Month(m) => json!({
            "type": "month",
            "month": m.month,
            "label": m.label,
            "days": m.days.iter().map(|d| json!({
                "date": d.date,
                "day": d.day,
                "state": day_state_name(d.state),
                "actionId": d.action.as_ref().map(|a| &a.name),
                "payload": d.action.as_ref().map(|a| variant_map_json(&a.args)),
                "menu": d.menu.iter().map(convert_menu_item_json).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
        LineContent::Chart(c) => json!({
            "type": "chart",
            "kind": match c.kind { ChartKind::Line => "line", ChartKind::Bar => "bar" },
            "title": c.title,
            "labels": c.labels,
            "series": c.series.iter().map(|s| json!({
                "name": s.name,
                "values": s.values,
            })).collect::<Vec<_>>(),
        }),
        LineContent::Pictures(p) => json!({
            "type": "pictures",
            "label": p.label,
            "items": p.items.iter().map(|pic| json!({
                "src": pic.src,
                "alt": pic.alt,
                "caption": pic.caption,
                "web": pic.web,
                "host": pic.host,
            })).collect::<Vec<_>>(),
        }),
        LineContent::Header(h) => json!({
            "type": "header",
            "title": h.title,
            "text": h.text,
            "button": h.button.as_ref().map(convert_control_json),
        }),
        LineContent::Tabs(t) => json!({
            "type": "tabs",
            "label": t.label,
            "selected": t.selected,
            "items": t.items.iter().map(|item| json!({
                "label": item.label,
                "icon": item.icon,
                "viewId": item.target.view,
                "params": variant_map_json(&item.target.params),
                "selected": item.selected,
            })).collect::<Vec<_>>(),
        }),
        LineContent::Timer(t) => json!({
            "type": "timer",
            "stopLabel": t.stop,
        }),
        LineContent::Pager(p) => json!({
            "type": "pager",
            "title": p.title,
            "previous": p.previous.as_ref().map(|s| json!({
                "label": s.label,
                "viewId": s.target.view,
                "params": variant_map_json(&s.target.params),
            })),
            "next": p.next.as_ref().map(|s| json!({
                "label": s.label,
                "viewId": s.target.view,
                "params": variant_map_json(&s.target.params),
            })),
            "reset": p.reset.as_ref().map(|s| json!({
                "label": s.label,
                "viewId": s.target.view,
                "params": variant_map_json(&s.target.params),
            })),
        }),
        LineContent::BuiltinSlot(b) => json!({
            "type": "builtinSlot",
            "slot": b.slot,
            "fallback": b.fallback,
        }),
        LineContent::TableHead(_)
        | LineContent::TableRow(_)
        | LineContent::HeatmapHead(_)
        | LineContent::HeatmapRow(_) => json!({ "type": "divider" }),
    }
}

fn convert_lines_slice_json(lines: &[&LineContent]) -> Vec<JsonValue> {
    let mut out = Vec::new();
    let mut idx = 0;
    while idx < lines.len() {
        match lines[idx] {
            LineContent::TableHead(head) => {
                let mut rows = Vec::new();
                idx += 1;
                while idx < lines.len()
                    && let LineContent::TableRow(row) = lines[idx]
                {
                    rows.push(row.cells.clone());
                    idx += 1;
                }
                out.push(json!({
                    "type": "table",
                    "columns": head.cells,
                    "rows": rows,
                }));
            }
            LineContent::TableRow(row) => {
                out.push(json!({
                    "type": "table",
                    "columns": Vec::<String>::new(),
                    "rows": vec![row.cells.clone()],
                }));
                idx += 1;
            }
            LineContent::HeatmapHead(head) => {
                let mut rows = Vec::new();
                idx += 1;
                while idx < lines.len()
                    && let LineContent::HeatmapRow(row) = lines[idx]
                {
                    rows.push(json!({
                        "label": row.label,
                        "note": row.note,
                        "cells": row.cells.iter().map(|c| json!({
                            "level": c.level,
                            "text": c.text,
                        })).collect::<Vec<_>>(),
                    }));
                    idx += 1;
                }
                out.push(json!({
                    "type": "heatmap",
                    "label": head.label,
                    "columns": head.columns,
                    "rows": rows,
                    "notes": head.notes,
                }));
            }
            LineContent::HeatmapRow(row) => {
                out.push(json!({
                    "type": "heatmap",
                    "label": "",
                    "columns": Vec::<String>::new(),
                    "rows": vec![json!({
                        "label": row.label,
                        "note": row.note,
                        "cells": row.cells.iter().map(|c| json!({
                            "level": c.level,
                            "text": c.text,
                        })).collect::<Vec<_>>(),
                    })],
                    "notes": row.notes,
                }));
                idx += 1;
            }
            other => {
                out.push(convert_single_line_json(other));
                idx += 1;
            }
        }
    }
    out
}

/// Convert a parsed `viewtree::Line` slice into a `stack` `ExtNodeDto` JSON value matching
/// `web/src/shell/ExtensionViewRenderer.tsx`.
pub fn view_lines_to_json(lines: &[Line]) -> JsonValue {
    let mut children: Vec<JsonValue> = Vec::new();
    let mut plain_run: Vec<&LineContent> = Vec::new();
    let mut card_run: Vec<&LineContent> = Vec::new();

    let flush_plain = |run: &mut Vec<&LineContent>, out: &mut Vec<JsonValue>| {
        if !run.is_empty() {
            out.extend(convert_lines_slice_json(run));
            run.clear();
        }
    };
    let flush_card = |run: &mut Vec<&LineContent>, out: &mut Vec<JsonValue>| {
        if !run.is_empty() {
            out.push(json!({
                "type": "card",
                "children": convert_lines_slice_json(run),
            }));
            run.clear();
        }
    };

    for line in lines {
        match line.card {
            CardPart::None => {
                flush_card(&mut card_run, &mut children);
                plain_run.push(&line.content);
            }
            CardPart::Only => {
                flush_plain(&mut plain_run, &mut children);
                flush_card(&mut card_run, &mut children);
                let content_ref = &line.content;
                let inner = convert_lines_slice_json(std::slice::from_ref(&content_ref));
                children.push(json!({
                    "type": "card",
                    "children": inner,
                }));
            }
            CardPart::First => {
                flush_plain(&mut plain_run, &mut children);
                flush_card(&mut card_run, &mut children);
                card_run.push(&line.content);
            }
            CardPart::Middle => {
                flush_plain(&mut plain_run, &mut children);
                card_run.push(&line.content);
            }
            CardPart::Last => {
                flush_plain(&mut plain_run, &mut children);
                card_run.push(&line.content);
                flush_card(&mut card_run, &mut children);
            }
        }
    }
    flush_plain(&mut plain_run, &mut children);
    flush_card(&mut card_run, &mut children);

    json!({
        "type": "stack",
        "children": children,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_host::testing::FixedClock;
    use brulion_vault::MemFs;
    use jiff::civil;

    #[test]
    fn render_wasm_view_allows_writes_on_action_and_blocks_writes_on_read_only_render() {
        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/vault/journals");
        fs.write_file(
            "/vault/Nawyki.md",
            "- nawyk:: Spacer\n  harmonogram:: codziennie\n".as_bytes(),
            None,
        );
        fs.write_file("/vault/journals/2026-12-13.md", b"- Start dnia\n", None);

        let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(
            civil::date(2026, 12, 13).at(10, 0, 0, 0),
            1_797_156_000_000,
        ));
        let tz = TimeZone::UTC;
        let mut vault = Vault::new(
            "/vault",
            "/vault/.brulion/state",
            Arc::clone(&fs) as Arc<dyn VaultFs>,
            Arc::new(OverlayVaultClock {
                clock: Arc::clone(&clock),
                time_zone: tz.clone(),
            }),
        );
        vault.open().expect("open vault");
        let mut index = build_index(&mut vault);

        let mut runtime = ExtensionRuntimeState::new();
        let enabled = HashMap::new();

        // 1. Read-only render (`action: None`) MUST NOT mutate the vault.
        let (read_res, read_mutated) = runtime
            .render_wasm_view(
                Arc::clone(&fs) as Arc<dyn VaultFs>,
                Arc::clone(&clock),
                tz.clone(),
                "/vault",
                &mut vault,
                &mut index,
                &enabled,
                &ExtensionSandboxRenderViewParams {
                    extension_id: "nawyki".to_string(),
                    view_id: Some("month".to_string()),
                    action: None,
                    payload: None,
                },
                UiLanguage::Pl,
            )
            .expect("nawyki render");
        assert!(read_res.ok, "render failed: {:?}", read_res.error);
        assert!(!read_mutated, "read-only render must not mutate vault");

        // 2. Action `set` on `nawyki` (which has `write` permission) runs with `dry_run: false`,
        // persists the habit check into the journal, and immediately refreshes rendered output.
        let (act_res, act_mutated) = runtime
            .render_wasm_view(
                Arc::clone(&fs) as Arc<dyn VaultFs>,
                Arc::clone(&clock),
                tz,
                "/vault",
                &mut vault,
                &mut index,
                &enabled,
                &ExtensionSandboxRenderViewParams {
                    extension_id: "nawyki".to_string(),
                    view_id: Some("month".to_string()),
                    action: Some("set".to_string()),
                    payload: Some(json!({
                        "name": "Spacer",
                        "date": "2026-12-13",
                        "state": "done"
                    })),
                },
                UiLanguage::Pl,
            )
            .expect("nawyki action");
        assert!(act_res.ok, "action render failed: {:?}", act_res.error);
        assert!(
            act_mutated,
            "action with write permission must persist to vault"
        );
        let journal = vault
            .read_text("journals/2026-12-13.md")
            .expect("journal readable");
        assert!(
            journal.contains("Spacer"),
            "expected habit check written to journal, got: {journal}"
        );
    }

    #[test]
    fn builtin_extension_views_matches_live_wasm_manifests_across_languages() {
        use crate::ext_registry::builtin_extension_views;
        use brulion_extensions::builtin::builtin_extensions;

        let mut runtime = ExtensionRuntimeState::new();
        for lang in [UiLanguage::En, UiLanguage::Pl, UiLanguage::De] {
            for builtin in builtin_extensions() {
                let id = builtin.extension.id;
                let expected = runtime
                    .inspect_builtin_wasm(&id, lang)
                    .as_ref()
                    .map(summary_views_to_refs)
                    .filter(|v| !v.is_empty());
                let actual = builtin_extension_views(&id, lang);
                assert_eq!(
                    actual, expected,
                    "static builtin_extension_views drifted from live WASM manifest for `{id}` ({lang:?})"
                );
            }
        }
    }

    #[test]
    fn overlay_app_handler_serves_notebook_settings_and_errors_on_unsupported_ops() {
        use brulion_extensions::appapi::app_operations;

        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/vault");
        let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(
            civil::date(2026, 12, 13).at(10, 0, 0, 0),
            1_797_156_000_000,
        ));
        let mut vault = Vault::new(
            "/vault",
            "/vault/.brulion/state",
            Arc::clone(&fs) as Arc<dyn VaultFs>,
            Arc::new(OverlayVaultClock {
                clock,
                time_zone: TimeZone::UTC,
            }),
        );
        vault.open().expect("open vault");
        let index = build_index(&mut vault);
        let rc_vault = Rc::new(RefCell::new(vault));
        let rc_index = Rc::new(RefCell::new(index));
        let cfg_mutated = Rc::new(RefCell::new(false));

        // Every operation the engine knows is either genuinely served or returns an explicit error.
        for &op in app_operations() {
            let mut args = VariantMap::new();
            match op {
                "get" => {
                    args.insert("key".into(), vtext("weekStartsOn"));
                }
                "set" => {
                    args.insert("key".into(), vtext("weekStartsOn"));
                    args.insert("value".into(), vtext("sunday"));
                }
                "navigate" => {
                    args.insert("route".into(), vtext("calendar"));
                }
                "open" => {
                    args.insert("page".into(), vtext("Żółw"));
                }
                "run" => {
                    args.insert("id".into(), vtext("go.tasks"));
                }
                "toast" => {
                    args.insert("text".into(), vtext("Cześć"));
                }
                _ => {}
            }
            let res = handle_overlay_app_operation(
                &rc_vault,
                &rc_index,
                "pl",
                "nawyki",
                "month",
                true,
                &cfg_mutated,
                op,
                &args,
            );
            match op {
                "state" => {
                    let map = res.expect("state ok").to_map();
                    assert_eq!(map["view"].to_qstring(), "extension");
                    assert_eq!(map["language"].to_qstring(), "pl");
                    assert!(!map["version"].to_qstring().is_empty());
                }
                "settings" => {
                    let list = res.expect("settings ok").to_list();
                    assert!(
                        list.iter()
                            .any(|item| item.get("key").to_qstring() == "weekStartsOn"),
                        "expected notebook settings in overlay"
                    );
                }
                "get" => {
                    assert_eq!(res.expect("get ok").to_qstring(), "monday");
                }
                "set" => {
                    assert!(res.is_ok(), "notebook set failed: {res:?}");
                    assert!(*cfg_mutated.borrow());
                    assert_eq!(rc_vault.borrow().config().week_starts_on, 7);
                }
                "commands" | "navigate" | "open" | "back" | "run" | "toast" => {
                    let err = res.expect_err(&format!("{op} must error in overlay host"));
                    assert!(
                        err.contains(op),
                        "error for unsupported `{op}` must name the operation: {err}"
                    );
                }
                other => panic!("unexpected op {other}"),
            }
        }

        // Polish notebook folder path persists cleanly.
        let mut pol_args = VariantMap::new();
        pol_args.insert("key".into(), vtext("journalsFolder"));
        pol_args.insert("value".into(), vtext("Żółw/Dziennik"));
        handle_overlay_app_operation(
            &rc_vault,
            &rc_index,
            "pl",
            "nawyki",
            "month",
            true,
            &cfg_mutated,
            "set",
            &pol_args,
        )
        .expect("Polish journalsFolder persists");
        assert_eq!(rc_vault.borrow().config().journals_folder, "Żółw/Dziennik");

        // Read-only render (`allow_app_writes == false`) refuses `set`.
        let ro = handle_overlay_app_operation(
            &rc_vault,
            &rc_index,
            "pl",
            "nawyki",
            "month",
            false,
            &cfg_mutated,
            "set",
            &pol_args,
        );
        assert!(ro.is_err(), "read-only set must be refused");

        // Restricted/sensitive settings and device-only settings are refused.
        for key in [
            "biometricUnlock",
            "screenSecurity",
            "backgroundLockMinutes",
            "encryptionKeyTimeoutMinutes",
            "aiApiKey",
            "syncPassword",
            "remoteControl",
            "followsOutsideLinks",
            "webPicturesShown",
            "autoLoadXEmbeds",
            "autoLoadYouTubeEmbeds",
            "autoLoadMediaEmbeds",
            "autoLoadSocialEmbeds",
            "autoLoadLinkPreviews",
            "autoSaveLinksOffline",
            "restrictedMode",
            "theme",
        ] {
            let mut a = VariantMap::new();
            a.insert("key".into(), vtext(key));
            a.insert("value".into(), vtext("light"));
            assert!(
                handle_overlay_app_operation(
                    &rc_vault,
                    &rc_index,
                    "pl",
                    "nawyki",
                    "month",
                    true,
                    &cfg_mutated,
                    "get",
                    &a,
                )
                .is_err(),
                "get({key}) must error in overlay host"
            );
            assert!(
                handle_overlay_app_operation(
                    &rc_vault,
                    &rc_index,
                    "pl",
                    "nawyki",
                    "month",
                    true,
                    &cfg_mutated,
                    "set",
                    &a,
                )
                .is_err(),
                "set({key}) must error in overlay host"
            );
        }

        // Invalid notebook setting values are rejected cleanly.
        for (key, bad_val) in [
            ("weekStartsOn", vtext("funday")),
            ("journalFileFormat", vtext("static")),
            ("defaultReminderTime", vtext("99:99")),
            ("journalsFolder", vtext("../outside")),
            ("themePage", vtext("NoSuchTheme.md")),
        ] {
            let mut a = VariantMap::new();
            a.insert("key".into(), vtext(key));
            a.insert("value".into(), bad_val);
            assert!(
                handle_overlay_app_operation(
                    &rc_vault,
                    &rc_index,
                    "pl",
                    "nawyki",
                    "month",
                    true,
                    &cfg_mutated,
                    "set",
                    &a,
                )
                .is_err(),
                "invalid value for `{key}` must be rejected"
            );
        }
    }

    #[test]
    fn sidebar_width_is_restricted_from_extensions() {
        assert!(is_restricted_app_setting("sidebarWidth"));
        assert!(is_restricted_app_setting("sidebar_width"));
        assert!(is_restricted_app_setting("SIDEBAR-WIDTH"));
        assert!(is_restricted_app_setting("showAllFileTypes"));
        assert!(is_restricted_app_setting("show_all_file_types"));
        assert!(is_restricted_app_setting("SHOW-ALL-FILE-TYPES"));
    }

    #[test]
    fn blood_toolchain_setting_keys_are_restricted_from_extensions() {
        for key in [
            "bloodToolchainPath",
            "blood_toolchain_path",
            "BLOOD-TOOLCHAIN-PATH",
            "bloodBinaryPath",
            "blood_binary_path",
            "bloodPath",
            "blood_path",
            "bloodBin",
            "blood_bin",
            "bloodWasmLd",
            "blood_wasm_ld",
            "BLOOD-WASM-LD",
        ] {
            assert!(
                is_restricted_app_setting(key),
                "expected Blood toolchain key `{key}` to be restricted"
            );
        }
    }

    #[test]
    fn host_overlay_deduplicates_disk_wasm_plugin_entries() {
        let fixture_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../brulion-wasm-plugins/tests/fixtures/e2e_smoke.wasm");
        let wasm_bytes = std::fs::read(&fixture_path).expect("read e2e_smoke.wasm fixture");
        let fs = Arc::new(MemFs::new());
        let root = "/vault";
        let rel = "Plugins/Smoke.md";
        let ext_id = format!("wasm:{rel}");
        let note = "---\ntags: [plugin, wasm]\nwasm: e2e_smoke.wasm\npermissions: [write, app, ai]\n---\n\nSmoke.\n";
        fs.mkdir_p("/vault/Plugins");
        fs.write_file("/vault/Plugins/e2e_smoke.wasm", &wasm_bytes, None);
        fs.write_file("/vault/Plugins/Smoke.md", note.as_bytes(), None);
        let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(
            civil::date(2026, 12, 13).at(10, 0, 0, 0),
            1_797_156_000_000,
        ));
        let mut vault = Vault::new(
            root,
            "/vault/.brulion/state",
            Arc::clone(&fs) as Arc<dyn VaultFs>,
            Arc::new(OverlayVaultClock {
                clock,
                time_zone: TimeZone::UTC,
            }),
        );
        vault.open().expect("open vault");
        let index = build_index(&mut vault);

        let review = crate::extensions_m9b::extensions_approval_review(
            fs.as_ref(),
            Some(root),
            Some(&index),
            &crate::protocol::ExtensionApprovalReviewParams {
                id: ext_id.clone(),
                path: None,
            },
            UiLanguage::Pl,
        )
        .expect("review");
        crate::extensions_m9b::extensions_approve_version(
            fs.as_ref(),
            root,
            Some(&index),
            &crate::protocol::ExtensionApproveVersionParams {
                id: ext_id.clone(),
                path: None,
                expected_hash: review.hash,
                enable: Some(false),
            },
            UiLanguage::Pl,
            1,
        )
        .expect("approve");

        let mut enabled = HashMap::new();
        enabled.insert(ext_id.clone(), true);

        let mut state = ExtensionRuntimeState::default();
        let (base, _) = state.collect_overlay_with_inspected(
            fs.as_ref(),
            Some(root),
            Some(&index),
            &enabled,
            UiLanguage::Pl,
            false,
        );
        assert!(!base.commands.is_empty(), "commands");
        assert!(!base.destinations.is_empty(), "destinations");
        assert!(!base.contributions.is_empty(), "contributions");
        assert!(!base.input_rules.is_empty(), "input_rules");
        assert!(!base.tag_styles.is_empty(), "tag_styles");

        // Simulate a stale/overlapping host_overlay carrying the exact same disk wasm entries.
        let mut dup = ExtensionAppOverlayDto {
            commands: base
                .commands
                .iter()
                .filter(|c| c.extension == ext_id)
                .cloned()
                .collect(),
            destinations: base
                .destinations
                .iter()
                .filter(|d| d.extension == ext_id)
                .cloned()
                .collect(),
            contributions: base
                .contributions
                .iter()
                .filter(|c| c.extension == ext_id)
                .cloned()
                .collect(),
            input_rules: base
                .input_rules
                .iter()
                .filter(|r| r.extension == ext_id)
                .cloned()
                .collect(),
            tag_styles: base
                .tag_styles
                .iter()
                .filter(|s| s.extension == ext_id)
                .cloned()
                .collect(),
            ..ExtensionAppOverlayDto::default()
        };
        // Also add one unique command to ensure genuine new host_overlay entries are kept.
        dup.commands.push(ExtensionPaletteCommandDto {
            extension: ext_id.clone(),
            extension_title: "Smoke".to_owned(),
            command_id: "only-in-host".to_owned(),
            label: "Only in host".to_owned(),
            key: None,
        });
        state.set_host_overlay(Some(dup));

        let (merged, _) = state.collect_overlay_with_inspected(
            fs.as_ref(),
            Some(root),
            Some(&index),
            &enabled,
            UiLanguage::Pl,
            false,
        );
        for cmd in &base.commands {
            let count = merged
                .commands
                .iter()
                .filter(|c| c.extension == cmd.extension && c.command_id == cmd.command_id)
                .count();
            assert_eq!(
                count, 1,
                "command {} must not be duplicated",
                cmd.command_id
            );
        }
        assert_eq!(
            merged
                .commands
                .iter()
                .filter(|c| c.extension == ext_id && c.command_id == "only-in-host")
                .count(),
            1
        );
        for dest in &base.destinations {
            let count = merged
                .destinations
                .iter()
                .filter(|d| d.extension == dest.extension && d.view_id == dest.view_id)
                .count();
            assert_eq!(
                count, 1,
                "destination {} must not be duplicated",
                dest.view_id
            );
        }
        for contrib in &base.contributions {
            let count = merged
                .contributions
                .iter()
                .filter(|c| c.extension == contrib.extension && c.id == contrib.id)
                .count();
            assert_eq!(
                count, 1,
                "contribution {} must not be duplicated",
                contrib.id
            );
        }
        for rule in &base.input_rules {
            let count = merged
                .input_rules
                .iter()
                .filter(|r| {
                    r.extension == rule.extension
                        && r.r#match == rule.r#match
                        && r.replace == rule.replace
                        && r.word == rule.word
                })
                .count();
            assert_eq!(
                count, 1,
                "input rule {} must not be duplicated",
                rule.r#match
            );
        }
        for style in &base.tag_styles {
            let count = merged
                .tag_styles
                .iter()
                .filter(|s| s.extension == style.extension && s.tag == style.tag)
                .count();
            assert_eq!(count, 1, "tag style {} must not be duplicated", style.tag);
        }
    }

    #[test]
    fn builtin_slot_serializes_to_ext_node_json() {
        let lines = vec![Line {
            content: LineContent::BuiltinSlot(viewtree::BuiltinSlot {
                slot: "page.footer".into(),
                fallback: "Domyślna stopka ąćęłńóśźż".into(),
            }),
            card: CardPart::None,
        }];
        let json = view_lines_to_json(&lines);
        assert_eq!(
            json,
            json!({
                "type": "stack",
                "children": [
                    {
                        "type": "builtinSlot",
                        "slot": "page.footer",
                        "fallback": "Domyślna stopka ąćęłńóśźż"
                    }
                ]
            })
        );
    }

    #[test]
    fn host_overlay_merges_decorators_filters_protected_and_forwards_runtime_plugins() {
        let fs = MemFs::new();
        let mut rt = ExtensionRuntimeState::new();
        rt.set_host_overlay(Some(ExtensionAppOverlayDto {
            revision: 7,
            live: vec!["live-demo".into()],
            decorators: vec![
                ExtensionDecoratorDto {
                    extension: "live-demo".into(),
                    extension_title: "Live Demo".into(),
                    generation: 3,
                    id: "footer-wrap".into(),
                    slot: "page.footer".into(),
                    cardinality: crate::protocol::SlotCardinality::Wrap,
                    priority: 10,
                    order: None,
                    entry_key: String::new(),
                    view: "wrap_footer".into(),
                    params: serde_json::Map::new(),
                },
                ExtensionDecoratorDto {
                    extension: "live-demo".into(),
                    extension_title: "Live Demo".into(),
                    generation: 3,
                    id: "bad-settings".into(),
                    slot: "settings".into(),
                    cardinality: crate::protocol::SlotCardinality::Wrap,
                    priority: 99,
                    order: None,
                    entry_key: String::new(),
                    view: "hijack".into(),
                    params: serde_json::Map::new(),
                },
                ExtensionDecoratorDto {
                    extension: "disabled-ext".into(),
                    extension_title: "Disabled".into(),
                    generation: 1,
                    id: "blocked".into(),
                    slot: "page.header".into(),
                    cardinality: crate::protocol::SlotCardinality::Wrap,
                    priority: 5,
                    order: None,
                    entry_key: String::new(),
                    view: "v".into(),
                    params: serde_json::Map::new(),
                },
            ],
            runtime_plugins: vec![crate::protocol::RuntimePluginInspectDto {
                id: "live-demo".into(),
                name: "Live Demo".into(),
                generation: 3,
                abi_version: 2,
                ephemeral: true,
                status: "running".into(),
                ..crate::protocol::RuntimePluginInspectDto::default()
            }],
            ..ExtensionAppOverlayDto::default()
        }));

        let enabled = HashMap::new();
        let merged = rt.collect_overlay(&fs, None, None, None, &enabled, UiLanguage::Pl, true);
        assert_eq!(merged.decorators.len(), 1);
        assert_eq!(merged.decorators[0].id, "footer-wrap");
        assert_eq!(merged.decorators[0].generation, 3);
        assert_eq!(merged.runtime_plugins.len(), 1);
        assert_eq!(merged.runtime_plugins[0].generation, 3);
    }
}
