//! Connecting the browsers to the Web Clipper's host (`hostinstall.h`, docs/CLIPPER.md
//! "Installing"): the host manifests written where each browser looks ([`crate::nativehost`]'s
//! places), Brulion's own removed, and what is there now — for `brulion-cli clip install /
//! uninstall / status` and the app's Settings → Application → "Browser extension". Files are
//! written through a temporary file and renamed (a `QSaveFile`'s way); on Windows the registry key
//! naming the manifest is the host's: a [`Registry`] lent for it (used only when `os` is
//! Windows).

use std::fs;
use std::path::Path;

use brulion_qtjson::{JsonFormat, Value, parse, to_json};

use crate::nativehost::{
    Browser, Environment, Family, HostLocation, Os, Scope, chrome_extension_id, chrome_origin,
    family_of, firefox_extension_id, host_location, host_manifest, host_name,
};

/// The Windows registry, lent by the host (`QSettings` in its native format): the default value of
/// a key.
pub trait Registry {
    /// The key has a default value.
    fn has_default(&self, key: &str) -> bool;
    /// Set the key's default value; false when it could not be written.
    fn set_default(&mut self, key: &str, value: &str) -> bool;
    /// Remove the key.
    fn remove_key(&mut self, key: &str);
}

/// The registry of a system that has none (Linux, macOS).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoRegistry;

impl Registry for NoRegistry {
    fn has_default(&self, _key: &str) -> bool {
        false
    }

    fn set_default(&mut self, _key: &str, _value: &str) -> bool {
        false
    }

    fn remove_key(&mut self, _key: &str) {}
}

/// One browser's host: where it is, and what is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostState {
    pub location: HostLocation,
    /// The browser's profile folder exists (it is installed for this user); true when that cannot
    /// be told (the system's scope).
    pub browser_found: bool,
    /// Brulion's manifest is there (its "name").
    pub installed: bool,
    /// The program it names.
    pub program: String,
    /// … and that can be run.
    pub program_exists: bool,
    /// … and it is `self_program` (the same file).
    pub this_program: bool,
    /// It lets Brulion's extension in.
    pub extension_allowed: bool,
    /// Install / uninstall: why it failed ("" = fine).
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostSetup {
    pub os: Os,
    pub scope: Scope,
    pub env: Environment,
    /// The program the manifests name (absolute).
    pub program: String,
    /// More Chromium extension ids to let in.
    pub extra_chrome_ids: Vec<String>,
    /// Compute, write nothing.
    pub dry_run: bool,
}

impl Default for HostSetup {
    fn default() -> Self {
        HostSetup {
            os: Os::Linux,
            scope: Scope::User,
            env: Environment::default(),
            program: String::new(),
            extra_chrome_ids: Vec::new(),
            dry_run: false,
        }
    }
}

/// `QDir::toNativeSeparators`.
fn native(path: &str) -> String {
    if cfg!(windows) {
        path.replace('/', "\\")
    } else {
        path.to_owned()
    }
}

/// `QDir::fromNativeSeparators`.
fn from_native(path: &str) -> String {
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    }
}

fn env_folder(name: &str) -> String {
    from_native(&std::env::var(name).unwrap_or_default())
}

/// `QDir::homePath()`: `$HOME` (`%USERPROFILE%` on Windows).
fn home_path() -> String {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    from_native(&std::env::var(name).unwrap_or_default())
}

/// The manifest at `path` when it is Brulion's host (its "name").
fn our_manifest(path: &str) -> Option<brulion_qtjson::Object> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > 64 * 1024 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    match parse(&bytes) {
        Ok(Value::Object(o)) if o.value("name").to_qstring() == host_name() => Some(o),
        _ => None,
    }
}

fn registry_names(registry: &dyn Registry, key: &str) -> bool {
    !key.is_empty() && registry.has_default(key)
}

/// `QFileInfo::isExecutable()`: someone may run it (any execute bit on Unix).
fn is_executable(path: &str) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

/// `QFileInfo::canonicalFilePath()`: "" for a file that is not there.
fn canonical(path: &str) -> String {
    fs::canonicalize(path)
        .ok()
        .and_then(|p| p.to_str().map(from_native))
        .unwrap_or_default()
}

/// The environment of this process (`$HOME`, `$XDG_CONFIG_HOME`, `%LOCALAPPDATA%`, …).
pub fn current_environment() -> Environment {
    Environment {
        home: home_path(),
        xdg_config_home: env_folder("XDG_CONFIG_HOME"),
        local_app_data: env_folder("LOCALAPPDATA"),
        app_data: env_folder("APPDATA"),
        program_data: env_folder("ProgramData"),
        system_root: String::new(),
    }
}

/// The program the manifests should name when started as `application_file_path`: the AppImage
/// (`$APPIMAGE`), a stable link on `PATH` (or /run/current-system/sw/bin, ~/.nix-profile/bin) to
/// a program of the Nix store — a store path is gone after an upgrade and a garbage collection —,
/// else the program itself.
pub fn default_host_program(application_file_path: &str) -> String {
    default_host_program_in(
        application_file_path,
        &std::env::var("APPIMAGE").unwrap_or_default(),
        &std::env::var("PATH").unwrap_or_default(),
        &home_path(),
    )
}

/// [`default_host_program`] with the environment given: `$APPIMAGE`, `$PATH`, the home folder.
pub fn default_host_program_in(
    application_file_path: &str,
    app_image: &str,
    path: &str,
    home: &str,
) -> String {
    if !app_image.is_empty() && fs::metadata(app_image).is_ok_and(|m| m.is_file()) {
        return app_image.to_owned();
    }
    if application_file_path.starts_with("/nix/store/") {
        let name = application_file_path.rsplit('/').next().unwrap_or_default();
        let mut dirs: Vec<String> = path
            .split(':')
            .filter(|d| !d.is_empty())
            .map(str::to_owned)
            .collect();
        dirs.push("/run/current-system/sw/bin".to_owned());
        dirs.push(format!("{home}/.nix-profile/bin"));
        for dir in dirs {
            if dir.starts_with("/nix/store/") {
                continue;
            }
            let candidate = format!("{dir}/{name}");
            if is_executable(&candidate) && canonical(&candidate).starts_with("/nix/store/") {
                return std::path::absolute(&candidate)
                    .ok()
                    .and_then(|p| p.to_str().map(str::to_owned))
                    .unwrap_or(candidate);
            }
        }
    }
    application_file_path.to_owned()
}

/// NixOS: the system's browsers get the host through the module (no /etc writes of ours).
pub fn is_nix_os() -> bool {
    Path::new("/etc/NIXOS").exists()
}

/// The state of `browser`'s host (`self_program`: compared with the manifest's program).
pub fn host_state(
    browser: Browser,
    os: Os,
    scope: Scope,
    env: &Environment,
    self_program: &str,
    registry: &dyn Registry,
) -> HostState {
    let location = host_location(browser, os, scope, env);
    let browser_found = if location.browser_folder.is_empty() {
        true
    } else {
        Path::new(&location.browser_folder).is_dir()
    };
    let mut s = HostState {
        location,
        browser_found,
        installed: false,
        program: String::new(),
        program_exists: false,
        this_program: false,
        extension_allowed: false,
        error: String::new(),
    };
    let manifest = our_manifest(&s.location.manifest_path);
    // On Windows the browser reads the manifest only through its registry key.
    s.installed = manifest.is_some()
        && (s.location.registry_key.is_empty()
            || registry_names(registry, &s.location.registry_key));
    let Some(manifest) = manifest else {
        return s;
    };
    s.program = manifest.value("path").to_qstring();
    s.program_exists = is_executable(&s.program);
    let this = canonical(self_program);
    s.this_program = !this.is_empty() && canonical(&s.program) == this;
    let firefox = family_of(browser) == Family::Firefox;
    let (key, wanted) = if firefox {
        ("allowed_extensions", firefox_extension_id().to_owned())
    } else {
        ("allowed_origins", chrome_origin(chrome_extension_id()))
    };
    s.extension_allowed = manifest
        .value(key)
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(wanted.as_str())));
    s
}

/// Write `path` through a temporary file in its folder and rename it over (`QSaveFile`).
fn save_file(path: &str, bytes: &[u8]) -> std::io::Result<()> {
    let target = Path::new(path);
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("manifest");
    let temp = target.with_file_name(format!(".{name}.tmp{}", std::process::id()));
    let written = fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, target));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

/// Write `browser`'s manifest naming `setup.program` (and, on Windows, its registry key). The
/// state after it (`error` when it failed; nothing written in a dry run).
pub fn install_host(browser: Browser, setup: &HostSetup, registry: &mut dyn Registry) -> HostState {
    let mut s = host_state(
        browser,
        setup.os,
        setup.scope,
        &setup.env,
        &setup.program,
        registry,
    );
    if setup.dry_run {
        return s;
    }
    let extra: Vec<&str> = setup.extra_chrome_ids.iter().map(String::as_str).collect();
    let manifest = host_manifest(family_of(browser), &native(&setup.program), &extra);
    let folder = Path::new(&s.location.manifest_path)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    if fs::create_dir_all(&folder).is_err() {
        s.error = format!(
            "Could not create the folder {}",
            native(&folder.to_string_lossy())
        );
        return s;
    }
    let json = to_json(&Value::Object(manifest), JsonFormat::Indented);
    if let Err(e) = save_file(&s.location.manifest_path, json.as_bytes()) {
        s.error = e.to_string();
        return s;
    }
    if !s.location.registry_key.is_empty()
        && !registry.set_default(&s.location.registry_key, &native(&s.location.manifest_path))
    {
        s.error = format!(
            "Could not write the registry key {}",
            s.location.registry_key
        );
        return s;
    }
    host_state(
        browser,
        setup.os,
        setup.scope,
        &setup.env,
        &setup.program,
        registry,
    )
}

/// Remove Brulion's manifest of `browser` (another program's file of that name stays) and its
/// registry key. `keep_shared`: browsers whose host stays — on Windows the Chromium browsers
/// share one file, removed only with the last of them.
pub fn uninstall_host(
    browser: Browser,
    setup: &HostSetup,
    keep_shared: &[Browser],
    registry: &mut dyn Registry,
) -> HostState {
    let mut s = host_state(
        browser,
        setup.os,
        setup.scope,
        &setup.env,
        &setup.program,
        registry,
    );
    let ours = our_manifest(&s.location.manifest_path).is_some();
    if setup.dry_run || (!ours && !registry_names(registry, &s.location.registry_key)) {
        return s;
    }
    let mut file_stays = false;
    if !s.location.registry_key.is_empty() {
        registry.remove_key(&s.location.registry_key);
        for &other in keep_shared {
            if other != browser && family_of(other) == family_of(browser) {
                let key = host_location(other, setup.os, setup.scope, &setup.env).registry_key;
                file_stays = file_stays || registry_names(registry, &key);
            }
        }
    }
    if ours && !file_stays && fs::remove_file(&s.location.manifest_path).is_err() {
        s.error = format!("Could not remove {}", native(&s.location.manifest_path));
        return s;
    }
    host_state(
        browser,
        setup.os,
        setup.scope,
        &setup.env,
        &setup.program,
        registry,
    )
}
