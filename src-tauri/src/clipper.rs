//! Web Clipper native messaging host installation, configuration, and dry-run clip preview
//! backed by [`brulion_clipper`].
//!
//! Supports:
//! - Detecting & registering native messaging host manifests for Google Chrome, Chromium, Brave,
//!   Microsoft Edge, Firefox (via [`brulion_clipper::hostinstall`]), plus Vivaldi, Opera, and Zen
//!   browser profile directories.
//! - Persisting default clip settings (`destination`, `folder`, `heading`, `template`,
//!   `downloadImages`, `extraChromeIds`) in `shell-state.json`.
//! - Dry-run clip preview (`clipper_preview_clip`) converting a fetched web page or provided HTML
//!   into Markdown via [`brulion_clipper::convert_html`] and [`brulion_clipper::fill_clip_template`]
//!   without writing any files into the vault.
//! - Native messaging stdio launch detection (`maybe_run_native_messaging_host`) when invoked
//!   directly by a browser extension.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use brulion_clipper::article::{PictureList, convert_html, replace_picture_tokens};
use brulion_clipper::cliptemplate::{
    ClipValues, TemplateFill, builtin_template, fill_clip_template,
};
use brulion_clipper::hostinstall::{
    HostSetup, NoRegistry, Registry, current_environment, default_host_program, host_state,
    install_host, is_nix_os, uninstall_host,
};
use brulion_clipper::nativehost::{
    Browser, Environment, Family, Os, Scope, all_browsers, browser_id, browser_name, current_os,
    host_manifest, host_name, parse_browser,
};
use brulion_dates::UiLocale;
use brulion_qtjson::{JsonFormat, Value as QtValue, parse as parse_qt_json, to_json};
use brulion_qurl::{ParsingMode, Url};
use brulion_util::paths as vault_paths;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::paths::{
    PersistedClipperConfig, load_clipper_config, save_clipper_config, vault_state_path,
};
use crate::sync::{build_http_client, execute_http_request};

const MAX_PREVIEW_HTML_BYTES: i64 = 4 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipperBrowserStatusDto {
    pub id: String,
    pub name: String,
    pub family: String,
    pub detected: bool,
    pub connected: bool,
    pub manifest_path: String,
    pub program_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipperStatusDto {
    pub supported: bool,
    pub is_nix_os: bool,
    pub program_path: String,
    pub browsers: Vec<ClipperBrowserStatusDto>,
    pub config: PersistedClipperConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipperInstallRequest {
    #[serde(default)]
    pub browsers: Vec<String>,
    #[serde(default)]
    pub extra_chrome_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipperPreviewRequest {
    pub url: String,
    #[serde(default)]
    pub html: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub config: Option<PersistedClipperConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipperPreviewResult {
    pub ok: bool,
    pub target_path: String,
    pub title: String,
    pub markdown: String,
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------------------
// Platform Registry & Extra Browsers (Vivaldi / Opera / Zen)
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
struct WindowsHostRegistry;

#[cfg(target_os = "windows")]
impl Registry for WindowsHostRegistry {
    fn has_default(&self, key: &str) -> bool {
        let Some((root, subkey)) = split_windows_registry_key(key) else {
            return false;
        };
        root.open(subkey)
            .and_then(|k| k.get_string(""))
            .is_ok_and(|v| !v.is_empty())
    }

    fn set_default(&mut self, key: &str, value: &str) -> bool {
        let Some((root, subkey)) = split_windows_registry_key(key) else {
            return false;
        };
        root.create(subkey)
            .and_then(|k| k.set_string("", value))
            .is_ok()
    }

    fn remove_key(&mut self, key: &str) {
        if let Some((root, subkey)) = split_windows_registry_key(key) {
            let _ = root.remove_tree(subkey);
        }
    }
}

#[cfg(target_os = "windows")]
fn split_windows_registry_key(key: &str) -> Option<(&'static windows_registry::Key, &str)> {
    if let Some(rest) = key.strip_prefix("HKEY_CURRENT_USER\\") {
        Some((windows_registry::CURRENT_USER, rest))
    } else if let Some(rest) = key.strip_prefix("HKEY_LOCAL_MACHINE\\") {
        Some((windows_registry::LOCAL_MACHINE, rest))
    } else {
        None
    }
}

#[cfg(not(target_os = "windows"))]
fn with_registry<T>(f: impl FnOnce(&mut dyn Registry) -> T) -> T {
    let mut reg = NoRegistry;
    f(&mut reg)
}

#[cfg(target_os = "windows")]
fn with_registry<T>(f: impl FnOnce(&mut dyn Registry) -> T) -> T {
    let mut reg = WindowsHostRegistry;
    f(&mut reg)
}

#[derive(Clone, Copy)]
struct ExtraBrowserDef {
    id: &'static str,
    name: &'static str,
    family: Family,
}

const EXTRA_BROWSERS: [ExtraBrowserDef; 3] = [
    ExtraBrowserDef {
        id: "vivaldi",
        name: "Vivaldi",
        family: Family::Chromium,
    },
    ExtraBrowserDef {
        id: "opera",
        name: "Opera",
        family: Family::Chromium,
    },
    ExtraBrowserDef {
        id: "zen",
        name: "Zen Browser",
        family: Family::Firefox,
    },
];

fn extra_browser_paths(def: ExtraBrowserDef, os: Os, env: &Environment) -> (String, String) {
    let file = format!("{}.json", host_name());
    let config = if env.xdg_config_home.is_empty() {
        format!("{}/.config", env.home.trim_end_matches('/'))
    } else {
        env.xdg_config_home.trim_end_matches('/').to_owned()
    };
    let home = env.home.trim_end_matches('/');
    match (os, def.id) {
        (Os::Linux, "vivaldi") => (
            format!("{config}/vivaldi"),
            format!("{config}/vivaldi/NativeMessagingHosts/{file}"),
        ),
        (Os::Linux, "opera") => (
            format!("{config}/opera"),
            format!("{config}/opera/NativeMessagingHosts/{file}"),
        ),
        (Os::Linux, "zen") => (
            format!("{home}/.zen"),
            format!("{home}/.mozilla/native-messaging-hosts/{file}"),
        ),
        (Os::MacOs, "vivaldi") => (
            format!("{home}/Library/Application Support/Vivaldi"),
            format!("{home}/Library/Application Support/Vivaldi/NativeMessagingHosts/{file}"),
        ),
        (Os::MacOs, "opera") => (
            format!("{home}/Library/Application Support/com.operasoftware.Opera"),
            format!(
                "{home}/Library/Application Support/com.operasoftware.Opera/NativeMessagingHosts/{file}"
            ),
        ),
        (Os::MacOs, "zen") => (
            format!("{home}/Library/Application Support/zen"),
            format!("{home}/Library/Application Support/Mozilla/NativeMessagingHosts/{file}"),
        ),
        _ => (String::new(), String::new()),
    }
}

fn extra_browser_status(
    def: ExtraBrowserDef,
    os: Os,
    env: &Environment,
    _program: &str,
) -> ClipperBrowserStatusDto {
    let (profile_dir, manifest_path) = extra_browser_paths(def, os, env);
    let detected = !profile_dir.is_empty() && Path::new(&profile_dir).is_dir();
    let (connected, installed_prog) = if !manifest_path.is_empty()
        && let Ok(bytes) = fs::read(&manifest_path)
        && let Ok(QtValue::Object(obj)) = parse_qt_json(&bytes)
        && obj.value("name").to_qstring() == host_name()
    {
        (true, obj.value("path").to_qstring())
    } else {
        (false, String::new())
    };
    ClipperBrowserStatusDto {
        id: def.id.to_owned(),
        name: def.name.to_owned(),
        family: if def.family == Family::Firefox {
            "firefox".to_owned()
        } else {
            "chromium".to_owned()
        },
        detected,
        connected,
        manifest_path,
        program_path: installed_prog,
        error: None,
    }
}

fn resolve_host_program_path() -> String {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned))
        .unwrap_or_default();
    if exe.is_empty() {
        return String::new();
    }
    // Prefer sibling `brulion-cli` when installed next to the GUI executable.
    let exe_path = PathBuf::from(&exe);
    if let Some(dir) = exe_path.parent() {
        let cli_name = if cfg!(windows) {
            "brulion-cli.exe"
        } else {
            "brulion-cli"
        };
        let sibling = dir.join(cli_name);
        if sibling.is_file()
            && let Some(s) = sibling.to_str()
        {
            return default_host_program(s);
        }
    }
    default_host_program(&exe)
}

fn validate_extra_chrome_ids(ids: &[String]) -> Result<(), String> {
    for raw in ids {
        let id = raw.trim().to_ascii_lowercase();
        if id.is_empty() {
            continue;
        }
        let valid = id.chars().count() == 32 && id.chars().all(|c| ('a'..='p').contains(&c));
        if !valid {
            return Err(format!(
                "Invalid Chromium extension ID '{raw}' (expected 32 lowercase letters a-p)"
            ));
        }
    }
    Ok(())
}

fn collect_status_in(
    os: Os,
    env: &Environment,
    program: &str,
    config: PersistedClipperConfig,
) -> ClipperStatusDto {
    let supported = !cfg!(any(target_os = "android", target_os = "ios"));
    let mut browsers = Vec::new();
    with_registry(|registry| {
        for browser in all_browsers() {
            let st = host_state(browser, os, Scope::User, env, program, registry);
            browsers.push(ClipperBrowserStatusDto {
                id: browser_id(browser).to_owned(),
                name: browser_name(browser).to_owned(),
                family: if browser == Browser::Firefox {
                    "firefox".to_owned()
                } else {
                    "chromium".to_owned()
                },
                detected: st.browser_found,
                connected: st.installed,
                manifest_path: st.location.manifest_path,
                program_path: st.program,
                error: if st.error.is_empty() {
                    None
                } else {
                    Some(st.error)
                },
            });
        }
    });
    for extra in EXTRA_BROWSERS {
        browsers.push(extra_browser_status(extra, os, env, program));
    }

    ClipperStatusDto {
        supported,
        is_nix_os: is_nix_os(),
        program_path: program.to_owned(),
        browsers,
        config,
    }
}

fn install_browsers_in(
    os: Os,
    env: &Environment,
    program: &str,
    browser_ids: &[String],
    extra_chrome_ids: &[String],
    config: PersistedClipperConfig,
) -> Result<ClipperStatusDto, String> {
    validate_extra_chrome_ids(extra_chrome_ids)?;
    let setup = HostSetup {
        os,
        scope: Scope::User,
        env: env.clone(),
        program: program.to_owned(),
        extra_chrome_ids: extra_chrome_ids.to_vec(),
        dry_run: false,
    };

    let targets: Vec<String> = if browser_ids.is_empty() {
        let current = collect_status_in(os, env, program, config.clone());
        current
            .browsers
            .into_iter()
            .filter(|b| b.detected)
            .map(|b| b.id)
            .collect()
    } else {
        browser_ids
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    };

    let mut errors: Vec<String> = Vec::new();
    with_registry(|registry| {
        for id in &targets {
            if let Some(browser) = parse_browser(id) {
                let st = install_host(browser, &setup, registry);
                if !st.error.is_empty() {
                    errors.push(format!("{}: {}", browser_name(browser), st.error));
                }
            } else if let Some(extra) = EXTRA_BROWSERS.iter().find(|e| e.id == id.as_str()) {
                let (_, manifest_path) = extra_browser_paths(*extra, os, env);
                if manifest_path.is_empty() {
                    continue;
                }
                let extra_refs: Vec<&str> = extra_chrome_ids.iter().map(String::as_str).collect();
                let manifest = host_manifest(extra.family, program, &extra_refs);
                let json = to_json(&QtValue::Object(manifest), JsonFormat::Indented);
                let target = Path::new(&manifest_path);
                if let Some(parent) = target.parent()
                    && let Err(e) = fs::create_dir_all(parent)
                {
                    errors.push(format!("{}: {e}", extra.name));
                    continue;
                }
                if let Err(e) = fs::write(target, json.as_bytes()) {
                    errors.push(format!("{}: {e}", extra.name));
                }
            }
        }
    });

    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    Ok(collect_status_in(os, env, program, config))
}

fn uninstall_browsers_in(
    os: Os,
    env: &Environment,
    program: &str,
    browser_ids: &[String],
    config: PersistedClipperConfig,
) -> Result<ClipperStatusDto, String> {
    let setup = HostSetup {
        os,
        scope: Scope::User,
        env: env.clone(),
        program: program.to_owned(),
        extra_chrome_ids: Vec::new(),
        dry_run: false,
    };
    let targets: Vec<String> = browser_ids
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let keep: Vec<Browser> = all_browsers()
        .into_iter()
        .filter(|b| !targets.iter().any(|id| id == browser_id(*b)))
        .collect();

    let mut errors: Vec<String> = Vec::new();
    with_registry(|registry| {
        for id in &targets {
            if let Some(browser) = parse_browser(id) {
                let st = uninstall_host(browser, &setup, &keep, registry);
                if !st.error.is_empty() {
                    errors.push(format!("{}: {}", browser_name(browser), st.error));
                }
            } else if let Some(extra) = EXTRA_BROWSERS.iter().find(|e| e.id == id.as_str()) {
                let (_, manifest_path) = extra_browser_paths(*extra, os, env);
                if !manifest_path.is_empty()
                    && Path::new(&manifest_path).is_file()
                    && let Err(e) = fs::remove_file(&manifest_path)
                {
                    errors.push(format!("{}: {e}", extra.name));
                }
            }
        }
    });
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    Ok(collect_status_in(os, env, program, config))
}

fn state_path_for_app<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .or_else(|_| app.path().app_data_dir())
        .ok()
        .map(|dir| vault_state_path(&dir))
}

fn extract_html_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let after_open = lower[start..].find('>')? + start + 1;
    let end = lower[after_open..].find("</title>")? + after_open;
    let raw = html[after_open..end].trim();
    if raw.is_empty() {
        None
    } else {
        Some(
            raw.replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&#39;", "'"),
        )
    }
}

pub fn build_clip_preview(
    url_raw: &str,
    html: &str,
    explicit_title: Option<&str>,
    config: &PersistedClipperConfig,
) -> Result<ClipperPreviewResult, String> {
    let trimmed_url = url_raw.trim();
    let parsed_url = Url::parse(trimmed_url, ParsingMode::Tolerant);
    if !parsed_url.is_valid() || !matches!(parsed_url.scheme(), "http" | "https") {
        return Err("Enter a valid http:// or https:// page address.".to_owned());
    }

    let domain = parsed_url.host().trim_start_matches("www.").to_owned();
    let title = explicit_title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| extract_html_title(html))
        .unwrap_or_else(|| {
            if domain.is_empty() {
                "Clipped page".to_owned()
            } else {
                domain.clone()
            }
        });

    let mut pictures = PictureList::default();
    let converted = convert_html(html, &parsed_url, &mut pictures, true);
    let content = replace_picture_tokens(&converted.markdown, &|idx: usize, _linked: bool| {
        pictures
            .pictures()
            .get(idx)
            .map(|p| {
                let alt = p.alt.trim();
                format!("![{alt}]({})", p.source)
            })
            .unwrap_or_default()
    });

    let values = ClipValues {
        title: title.clone(),
        url: parsed_url.to_encoded(),
        domain: domain.clone(),
        site: domain,
        content,
        content_text: converted.plain_text,
        tags: vec!["clipping".to_owned()],
        ..ClipValues::default()
    };

    let tpl = builtin_template(&config.template)
        .or_else(|| builtin_template("brulion"))
        .map_or("{{content}}\n", |t| t.text);
    let now = TimeZone::system().to_datetime(Timestamp::now());
    let markdown = fill_clip_template(
        tpl,
        &values,
        &TemplateFill {
            now,
            locale: UiLocale::English,
        },
    );

    let safe_name = vault_paths::sanitize_file_name(&title);
    let file_stem = if safe_name.is_empty() {
        "Clip".to_owned()
    } else {
        safe_name
    };
    let target_path = match config.destination.as_str() {
        "journal" => format!(
            "journals/{:04}-{:02}-{:02}.md",
            now.year(),
            now.month(),
            now.day()
        ),
        "heading" => {
            let folder = config.folder.trim().trim_matches('/');
            let heading = config.heading.trim();
            if folder.is_empty() {
                format!("{file_stem}.md ({heading})")
            } else {
                format!("{folder}/{file_stem}.md ({heading})")
            }
        }
        _ => {
            let folder = config.folder.trim().trim_matches('/');
            if folder.is_empty() {
                format!("{file_stem}.md")
            } else {
                format!("{folder}/{file_stem}.md")
            }
        }
    };

    Ok(ClipperPreviewResult {
        ok: true,
        target_path,
        title,
        markdown,
        warnings: Vec::new(),
    })
}

/// Checks if the current process was started by a browser as a Web Clipper native messaging host.
/// If so, reads length-prefixed JSON messages on `stdin` via `FrameDecoder`, replies with
/// `encode_frame`, and returns `true` so `main()` exits without opening the GUI window.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn maybe_run_native_messaging_host() -> bool {
    use std::io::{Read, Write};

    use brulion_clipper::nativehost::{
        chrome_extension_id, firefox_extension_id, is_native_messaging_launch,
    };
    use brulion_clipper::nativemessaging::{
        FrameDecoder, FrameError, MAX_INCOMING_BYTES, MAX_OUTGOING_BYTES, encode_frame,
    };
    use brulion_qtjson::Object;

    let args: Vec<String> = std::env::args().skip(1).collect();
    if !is_native_messaging_launch(&args) {
        return false;
    }

    let mut decoder = FrameDecoder::new(MAX_INCOMING_BYTES);
    let mut stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    let mut buf = [0u8; 8192];

    while let Ok(n) = stdin.read(&mut buf) {
        if n == 0 {
            break;
        }
        decoder.feed(&buf[..n]);
        while let Some(frame) = decoder.next_frame() {
            let mut reply = Object::new();
            if frame.error == FrameError::None {
                let action = frame.message.value("action").to_qstring();
                if action == "ping" || action == "status" {
                    reply.insert("ok", true);
                    reply.insert("host", host_name());
                    reply.insert("version", env!("CARGO_PKG_VERSION"));
                    reply.insert("chromeExtensionId", chrome_extension_id());
                    reply.insert("firefoxExtensionId", firefox_extension_id());
                } else {
                    reply.insert("ok", false);
                    reply.insert(
                        "error",
                        "Use brulion-cli as the native messaging host for full clip ingestion",
                    );
                }
            } else {
                reply.insert("ok", false);
                reply.insert("error", format!("{:?}", frame.error));
            }
            let encoded = encode_frame(&reply, MAX_OUTGOING_BYTES);
            if !encoded.is_empty() {
                let _ = stdout.write_all(&encoded);
                let _ = stdout.flush();
            }
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Tauri Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn clipper_get_status<R: Runtime>(app: AppHandle<R>) -> Result<ClipperStatusDto, String> {
    let config = state_path_for_app(&app)
        .map(|p| load_clipper_config(&p))
        .unwrap_or_default();
    let env = current_environment();
    let program = resolve_host_program_path();
    Ok(collect_status_in(current_os(), &env, &program, config))
}

#[tauri::command]
pub fn clipper_install_host<R: Runtime>(
    app: AppHandle<R>,
    request: ClipperInstallRequest,
) -> Result<ClipperStatusDto, String> {
    let state_path = state_path_for_app(&app);
    let mut config = state_path
        .as_deref()
        .map(load_clipper_config)
        .unwrap_or_default();
    if let Some(extra) = request.extra_chrome_ids {
        validate_extra_chrome_ids(&extra)?;
        config.extra_chrome_ids = extra;
        config.normalize();
        if let Some(path) = state_path.as_deref() {
            let _ = save_clipper_config(path, &config);
        }
    }
    let env = current_environment();
    let program = resolve_host_program_path();
    install_browsers_in(
        current_os(),
        &env,
        &program,
        &request.browsers,
        &config.extra_chrome_ids,
        config.clone(),
    )
}

#[tauri::command]
pub fn clipper_uninstall_host<R: Runtime>(
    app: AppHandle<R>,
    browsers: Vec<String>,
) -> Result<ClipperStatusDto, String> {
    let config = state_path_for_app(&app)
        .map(|p| load_clipper_config(&p))
        .unwrap_or_default();
    let env = current_environment();
    let program = resolve_host_program_path();
    uninstall_browsers_in(current_os(), &env, &program, &browsers, config)
}

#[tauri::command]
pub fn clipper_save_config<R: Runtime>(
    app: AppHandle<R>,
    mut config: PersistedClipperConfig,
) -> Result<PersistedClipperConfig, String> {
    validate_extra_chrome_ids(&config.extra_chrome_ids)?;
    config.normalize();
    if let Some(path) = state_path_for_app(&app) {
        save_clipper_config(&path, &config)?;
    }
    Ok(config)
}

#[tauri::command]
pub async fn clipper_preview_clip<R: Runtime>(
    app: AppHandle<R>,
    request: ClipperPreviewRequest,
) -> Result<ClipperPreviewResult, String> {
    let config = request.config.unwrap_or_else(|| {
        state_path_for_app(&app)
            .map(|p| load_clipper_config(&p))
            .unwrap_or_default()
    });
    let url = request.url.trim().to_owned();
    if let Some(html) = request.html {
        return build_clip_preview(&url, &html, request.title.as_deref(), &config);
    }

    let parsed = Url::parse(&url, ParsingMode::Tolerant);
    if !parsed.is_valid() || !matches!(parsed.scheme(), "http" | "https") {
        return Err("Enter a valid http:// or https:// page address.".to_owned());
    }

    let client = build_http_client()?;
    let handle = tauri::async_runtime::handle();
    let title_override = request.title;

    tauri::async_runtime::spawn_blocking(move || {
        let resp = handle.block_on(execute_http_request(
            client,
            "GET".to_owned(),
            parsed.to_encoded(),
            vec![(
                "Accept".to_owned(),
                "text/html,application/xhtml+xml".to_owned(),
            )],
            Vec::new(),
            20_000,
            MAX_PREVIEW_HTML_BYTES,
        ));
        if resp.status == 0 {
            let reason = if resp.network_error.is_empty() {
                "Network error".to_owned()
            } else {
                resp.network_error
            };
            return Err(format!("Could not fetch page: {reason}"));
        }
        if !(200..300).contains(&resp.status) {
            return Err(format!("Server returned HTTP {}", resp.status));
        }
        let html = String::from_utf8_lossy(&resp.body).into_owned();
        build_clip_preview(&url, &html, title_override.as_deref(), &config)
    })
    .await
    .map_err(|e| format!("Clipper preview task failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_clipper::nativehost::chrome_extension_id;

    #[test]
    fn clipper_install_and_uninstall_in_temp_linux_env() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_string_lossy().replace('\\', "/");
        let xdg = format!("{home}/.config");
        fs::create_dir_all(format!("{xdg}/google-chrome")).unwrap();
        fs::create_dir_all(format!("{home}/.mozilla")).unwrap();
        fs::create_dir_all(format!("{xdg}/vivaldi")).unwrap();

        let env = Environment {
            home: home.clone(),
            xdg_config_home: xdg,
            ..Environment::default()
        };
        let fake_prog = format!("{home}/brulion-cli");
        fs::write(&fake_prog, b"#!/bin/sh\n").unwrap();

        let status = collect_status_in(
            Os::Linux,
            &env,
            &fake_prog,
            PersistedClipperConfig::default(),
        );
        let chrome = status.browsers.iter().find(|b| b.id == "chrome").unwrap();
        assert!(chrome.detected);
        assert!(!chrome.connected);

        let installed = install_browsers_in(
            Os::Linux,
            &env,
            &fake_prog,
            &[
                "chrome".to_owned(),
                "firefox".to_owned(),
                "vivaldi".to_owned(),
            ],
            &[],
            PersistedClipperConfig::default(),
        )
        .unwrap();
        assert!(
            installed
                .browsers
                .iter()
                .find(|b| b.id == "chrome")
                .unwrap()
                .connected
        );
        assert!(
            installed
                .browsers
                .iter()
                .find(|b| b.id == "firefox")
                .unwrap()
                .connected
        );
        assert!(
            installed
                .browsers
                .iter()
                .find(|b| b.id == "vivaldi")
                .unwrap()
                .connected
        );

        let uninstalled = uninstall_browsers_in(
            Os::Linux,
            &env,
            &fake_prog,
            &["chrome".to_owned(), "vivaldi".to_owned()],
            PersistedClipperConfig::default(),
        )
        .unwrap();
        assert!(
            !uninstalled
                .browsers
                .iter()
                .find(|b| b.id == "chrome")
                .unwrap()
                .connected
        );
        assert!(
            uninstalled
                .browsers
                .iter()
                .find(|b| b.id == "firefox")
                .unwrap()
                .connected
        );
        assert!(
            !uninstalled
                .browsers
                .iter()
                .find(|b| b.id == "vivaldi")
                .unwrap()
                .connected
        );
    }

    #[test]
    fn clipper_preview_renders_markdown_without_writing_files() {
        let html = "<html><head><title>Zażółć Article</title></head><body><article><h1>Hello</h1><p>World <b>bold</b></p></article></body></html>";
        let cfg = PersistedClipperConfig {
            destination: "new-page".to_owned(),
            folder: "Clippings".to_owned(),
            template: "brulion".to_owned(),
            ..PersistedClipperConfig::default()
        };
        let preview = build_clip_preview("https://example.org/post", html, None, &cfg).unwrap();
        assert!(preview.ok);
        assert_eq!(preview.title, "Zażółć Article");
        assert!(preview.target_path.starts_with("Clippings/"));
        assert!(
            preview
                .markdown
                .contains("source: https://example.org/post")
        );
        assert!(preview.markdown.contains("**bold**"));
    }

    #[test]
    fn extra_chrome_id_validation_rejects_bad_ids() {
        assert!(
            validate_extra_chrome_ids(&["calcbkckojhmdfecpcohaangneahmkgg".to_owned()]).is_ok()
        );
        assert!(validate_extra_chrome_ids(&["too-short".to_owned()]).is_err());
        assert!(
            validate_extra_chrome_ids(&["zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz".to_owned()]).is_err()
        );
    }

    #[test]
    fn chrome_origin_matches_clipper_id() {
        assert!(
            brulion_clipper::nativehost::chrome_origin(chrome_extension_id())
                .starts_with("chrome-extension://")
        );
    }
}
