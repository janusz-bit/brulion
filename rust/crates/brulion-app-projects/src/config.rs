//! Project `t3.json` configuration (`src/app/shell/codeconfig.cpp`, docs/CODE.md "t3.json"):
//! scripts, `defaultThreadEnvMode`, `iconPath`, `worktreeSubmodules`, and
//! `worktreeSparsePatternsPath`. Never written by Brulion; parsed as untrusted data.

use brulion_qt::{clean_path, dir_file_path, from_utf8, left, simplified};
use brulion_qtjson::{Object, Value, parse};
use brulion_qurl::{ParsingMode, Url};
use brulion_tr::tr;
use brulion_util::strings::utf16_len;
use brulion_util::unicode::to_lower;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

use crate::host::{ProjectsFs, file_suffix_lower, is_absolute_path};
use crate::projects::{MAX_SCRIPTS, Script, T3_ICONS};

/// Maximum `t3.json` size read (256 KiB).
pub const MAX_CONFIG_BYTES: usize = 256 * 1024;

/// How often `t3.json` files are polled by size + mtime in addition to folder watching (ms).
pub const CONFIG_POLL_MS: u64 = 2000;

/// Debounce interval for `t3.json` change notifications (ms).
pub const CONFIG_DEBOUNCE_MS: u64 = 250;

/// Maximum sparse patterns file size (64 KiB).
const MAX_SPARSE_BYTES: usize = 64 * 1024;

/// Allowed picture extensions for `iconPath`.
const PICTURE_SUFFIXES: [&str; 7] = ["png", "svg", "jpg", "jpeg", "webp", "ico", "gif"];

/// A project's `t3.json` as read by [`parse_config`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Config {
    /// The file existed.
    pub found: bool,
    /// Why it was not used (`""` when valid): invalid JSON, not an object, too large.
    pub error: String,
    /// Warnings about omitted entries (invalid script, duplicate name, >50 scripts, …).
    pub warnings: Vec<String>,
    pub scripts: Vec<Script>,
    /// `"local"`, `"worktree"`, or `""`.
    pub default_thread_env_mode: String,
    /// `iconPath` resolved to an absolute canonical path inside the project (`""` if omitted or
    /// rejected).
    pub icon_path: String,
    /// `"recursive"`, `"top-level"`, `"none"`, or `""` (not specified: defaults to recursive).
    pub worktree_submodules: String,
    /// Patterns from `worktreeSparsePatternsPath` (git non-cone syntax; empty = no sparse
    /// checkout).
    pub sparse_patterns: Vec<String>,
}

/// Strips control and format characters (newlines, tabs, ANSI escapes, bidi controls), collapsing
/// runs of whitespace into single spaces.
pub fn clean_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c.general_category(),
            GeneralCategory::Control | GeneralCategory::Format
        ) {
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    simplified(&out)
}

/// Returns `true` when `host` refers to a reserved Tauri v2 internal pseudo-host
/// (`tauri.localhost`, `ipc.localhost`, `asset.localhost`, or subdomains thereof).
fn is_internal_tauri_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "tauri.localhost" | "ipc.localhost" | "asset.localhost"
    ) || lower.ends_with(".tauri.localhost")
        || lower.ends_with(".ipc.localhost")
        || lower.ends_with(".asset.localhost")
}

/// Validates and normalizes a script's `previewUrl`: only `http` or `https` URLs with a non-empty
/// host, no control characters, and no internal Tauri pseudo-host are accepted (`""` for anything
/// else).
pub fn preview_url_of(text: &str) -> String {
    if text.chars().any(char::is_control) {
        return String::new();
    }
    let url = Url::parse(text.trim(), ParsingMode::Strict);
    let scheme = url.scheme();
    let host = url.host();
    if !url.is_valid()
        || host.is_empty()
        || (scheme != "http" && scheme != "https")
        || is_internal_tauri_host(&host)
    {
        return String::new();
    }
    url.to_string_removing(false, false, false)
}

/// Converts a local filesystem path into a `file://` URL (`QUrl::fromLocalFile(path).toString()`).
pub fn file_url_from_local_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let mut url = Url::new("file:///");
    let normalized = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    url.set_path_decoded(&normalized);
    url.to_string_removing(false, false, false)
}

/// Extracts a local path from a user-supplied path or `file:` URL.
pub(crate) fn local_path_from_input(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.starts_with("file:") {
        Url::new(trimmed).to_local_file()
    } else {
        trimmed.to_owned()
    }
}

/// Reads an enum-like string field `key` against `allowed`; records `warning` if present with an
/// invalid value.
fn read_choice(
    o: &Object,
    key: &str,
    allowed: &[&str],
    field: &mut String,
    warning: String,
    warnings: &mut Vec<String>,
) {
    let value = o.value(key).to_qstring();
    if allowed.contains(&value.as_str()) {
        *field = value;
    } else if o.contains_key(key) {
        warnings.push(warning);
    }
}

fn read_env_mode(o: &Object, config: &mut Config) {
    read_choice(
        o,
        "defaultThreadEnvMode",
        &["local", "worktree"],
        &mut config.default_thread_env_mode,
        tr!(
            "brulion::shell::CodeProjects",
            "defaultThreadEnvMode is neither “local” nor “worktree”: left out."
        ),
        &mut config.warnings,
    );
}

fn read_submodules(o: &Object, config: &mut Config) {
    read_choice(
        o,
        "worktreeSubmodules",
        &["recursive", "top-level", "none"],
        &mut config.worktree_submodules,
        tr!(
            "brulion::shell::CodeProjects",
            "worktreeSubmodules is neither “recursive”, “top-level” nor “none”: left out."
        ),
        &mut config.warnings,
    );
}

/// Resolves `relative` inside `folder`, returning its canonical path if it exists as a regular
/// file strictly inside `folder` and is at most [`MAX_SPARSE_BYTES`].
fn sparse_file(relative: &str, folder: &str, fs: &dyn ProjectsFs) -> Option<String> {
    if relative.is_empty() || is_absolute_path(relative) || relative.starts_with("..") {
        return None;
    }
    let root = fs.canonical_path(folder)?;
    if root.is_empty() {
        return None;
    }
    let candidate = dir_file_path(folder, relative);
    let real = fs.canonical_path(&candidate)?;
    if real.is_empty() || !real.starts_with(&format!("{root}/")) {
        return None;
    }
    if !fs.is_file(&real) {
        return None;
    }
    let size = fs.file_size(&real)?;
    (size <= MAX_SPARSE_BYTES as u64).then_some(real)
}

fn read_sparse_patterns(o: &Object, folder: &str, fs: &dyn ProjectsFs, config: &mut Config) {
    if !o.contains_key("worktreeSparsePatternsPath") {
        return;
    }
    let relative = clean_path(o.value("worktreeSparsePatternsPath").to_qstring().trim());
    let Some(real) = sparse_file(&relative, folder, fs) else {
        config.warnings.push(tr!(
            "brulion::shell::CodeProjects",
            "worktreeSparsePatternsPath names no file of the project: no sparse checkout."
        ));
        return;
    };
    let Some(bytes) = fs.read_bytes(&real, MAX_SPARSE_BYTES) else {
        config.warnings.push(tr!(
            "brulion::shell::CodeProjects",
            "worktreeSparsePatternsPath names no file of the project: no sparse checkout."
        ));
        return;
    };
    for line in from_utf8(&bytes).split('\n') {
        let pattern = line.trim();
        if !pattern.is_empty() && !pattern.starts_with('#') {
            config.sparse_patterns.push(pattern.to_owned());
        }
    }
}

fn read_icon_path(o: &Object, folder: &str, fs: &dyn ProjectsFs, config: &mut Config) {
    let icon = o.value("iconPath");
    if !icon.is_string() || icon.to_qstring().trim().is_empty() {
        if o.contains_key("iconPath") && !icon.is_string() {
            config.warnings.push(tr!(
                "brulion::shell::CodeProjects",
                "iconPath is not text: left out."
            ));
        }
        return;
    }
    let relative = clean_path(icon.to_qstring().trim());
    let suffix = file_suffix_lower(&relative);
    let root = fs.canonical_path(folder).unwrap_or_default();
    let real = fs
        .canonical_path(&dir_file_path(folder, &relative))
        .unwrap_or_default();
    let bad_place = is_absolute_path(&relative)
        || relative.starts_with("..")
        || !PICTURE_SUFFIXES.contains(&suffix.as_str());
    if !bad_place && (root.is_empty() || real.is_empty() || !fs.is_file(&real)) {
        config.warnings.push(tr!(
            "brulion::shell::CodeProjects",
            "iconPath names no file of the project: left out."
        ));
    } else if bad_place || (real != root && !real.starts_with(&format!("{root}/"))) {
        config.warnings.push(tr!(
            "brulion::shell::CodeProjects",
            "iconPath must be a picture inside the project: left out."
        ));
    } else {
        config.icon_path = real;
    }
}

fn read_script_options(so: &Object, s: &mut Script, warnings: &mut Vec<String>) {
    let icon = so.value("icon");
    s.icon = if icon.is_string() && T3_ICONS.contains(&icon.to_qstring().as_str()) {
        icon.to_qstring()
    } else {
        "play".to_owned()
    };
    s.on_worktree = so.value("runOnWorktreeCreate").to_bool();
    s.wait = s.on_worktree && so.value("async").is_bool() && !so.value("async").to_bool();
    s.stop_on_settle = so.value("stopOnSettle").to_bool();
    s.run_on_settle = so.value("runOnSettle").to_bool();
    let preview = so.value("previewUrl");
    s.preview_url = preview_url_of(&preview.to_qstring());
    if !preview.is_undefined() && s.preview_url.is_empty() {
        warnings.push(tr!(
            "brulion::shell::CodeProjects",
            "The previewUrl of “%1” is no http or https address: left out.",
            s.name
        ));
    }
    s.auto_open_preview = !s.preview_url.is_empty() && so.value("autoOpenPreview").to_bool();
}

fn parse_script(
    v: &Value,
    n: usize,
    names: &[String],
    warnings: &mut Vec<String>,
) -> Option<Script> {
    let Some(so) = v.as_object() else {
        warnings.push(tr!(
            "brulion::shell::CodeProjects",
            "Script %1 is not an object: left out.",
            n
        ));
        return None;
    };
    let name = so.value("name");
    let command = so.value("command");
    if !name.is_string() || !command.is_string() {
        warnings.push(tr!(
            "brulion::shell::CodeProjects",
            "Script %1 has no name or command as text: left out.",
            n
        ));
        return None;
    }
    let mut s = Script {
        name: left(&clean_line(&name.to_qstring()), 60).to_owned(),
        command: command.to_qstring().trim().to_owned(),
        ..Script::default()
    };
    if s.name.is_empty() || s.command.is_empty() {
        warnings.push(tr!(
            "brulion::shell::CodeProjects",
            "Script %1 has an empty name or command: left out.",
            n
        ));
        return None;
    }
    if utf16_len(&s.command) > 4000 {
        warnings.push(tr!(
            "brulion::shell::CodeProjects",
            "The command of “%1” is longer than 4000 characters: left out.",
            s.name
        ));
        return None;
    }
    let lowered = to_lower(&s.name);
    if names.contains(&lowered) {
        warnings.push(tr!(
            "brulion::shell::CodeProjects",
            "A second script named “%1”: left out.",
            s.name
        ));
        return None;
    }
    read_script_options(so, &mut s, warnings);
    Some(s)
}

/// Parses `t3.json` bytes for a project rooted at `folder` (checking `iconPath` and
/// `worktreeSparsePatternsPath` against `fs`).
pub fn parse_config(data: &[u8], folder: &str, fs: &dyn ProjectsFs) -> Config {
    let mut config = Config {
        found: true,
        ..Config::default()
    };
    if data.len() > MAX_CONFIG_BYTES {
        config.error = tr!(
            "brulion::shell::CodeProjects",
            "t3.json is larger than %1 KB: it was not read.",
            MAX_CONFIG_BYTES / 1024
        );
        return config;
    }
    let doc = match parse(data) {
        Ok(doc) => doc,
        Err(err) => {
            config.error = tr!(
                "brulion::shell::CodeProjects",
                "t3.json is not valid JSON: %1 (at character %2).",
                err.error_string(),
                err.offset
            );
            return config;
        }
    };
    let Some(o) = doc.as_object() else {
        config.error = tr!(
            "brulion::shell::CodeProjects",
            "t3.json is not a JSON object."
        );
        return config;
    };

    read_env_mode(o, &mut config);
    read_submodules(o, &mut config);
    read_sparse_patterns(o, folder, fs, &mut config);
    read_icon_path(o, folder, fs, &mut config);

    let scripts_val = o.value("scripts");
    if !scripts_val.is_undefined() && !scripts_val.is_array() {
        config.warnings.push(tr!(
            "brulion::shell::CodeProjects",
            "scripts is not a list: left out."
        ));
    }
    let mut names: Vec<String> = Vec::new();
    for (idx, v) in scripts_val.items().iter().enumerate() {
        let Some(script) = parse_script(v, idx + 1, &names, &mut config.warnings) else {
            continue;
        };
        if config.scripts.len() >= MAX_SCRIPTS {
            config.warnings.push(tr!(
                "brulion::shell::CodeProjects",
                "More than %1 scripts: the others are left out.",
                MAX_SCRIPTS
            ));
            break;
        }
        names.push(to_lower(&script.name));
        config.scripts.push(script);
    }
    config
}

/// Returns a `"<size>:<mtime_ms>"` stamp for `folder/t3.json`, or `""` if not a file.
pub(crate) fn config_stamp(fs: &dyn ProjectsFs, folder: &str) -> String {
    let path = dir_file_path(folder, "t3.json");
    if fs.is_file(&path) {
        let size = fs.file_size(&path).unwrap_or(0);
        let mtime = fs.modified_ms(&path).unwrap_or(0);
        format!("{size}:{mtime}")
    } else {
        String::new()
    }
}
