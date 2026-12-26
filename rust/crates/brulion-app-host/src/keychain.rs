//! OS Keychain credential storage (`#![forbid(unsafe_code)]`).
//!
//! Keeps sync passwords, E2EE passphrases, AI API keys, GitHub/GitLab/Forgejo tokens, CalDAV
//! passwords, Syncthing API keys, and ACP bearer tokens out of plaintext `shell-state.json`
//! whenever the host OS credential store is available:
//! - Linux: freedesktop Secret Service via `secret-tool` (secret piped over `stdin`, never `argv`)
//! - macOS: Keychain via `security -i` (command piped over `stdin`)
//! - Windows: CurrentUser DPAPI via PowerShell `System.Security.Cryptography.ProtectedData`
//! - Android: app-private keystore directory (upgraded by `brulion-android` Keystore bridge)
//! - Fallback (headless containers / missing keyring daemon): owner-only `0600` `shell-state.json`
//!
//! Secrets are transparently migrated on save: when stored in the OS keychain, the JSON field is
//! replaced with [`KEYCHAIN_SENTINEL`], and resolved back into memory on load.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use brulion_text::fnv1a64_hex;
use serde::{Deserialize, Serialize};

/// Marker written to `shell-state.json` instead of plaintext when a secret lives in the OS
/// keychain.
pub const KEYCHAIN_SENTINEL: &str = "__brulion_keychain__";

/// Service identifier registered in the host OS credential store.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const SERVICE_NAME: &str = "io.github.januszbit.brulion";

/// Active credential storage backend reported to the frontend (never includes secret values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeychainStatusDto {
    pub backend: String,
    pub available: bool,
    pub stored_keys: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveBackend {
    #[cfg(target_os = "linux")]
    SecretService,
    #[cfg(target_os = "macos")]
    MacosKeychain,
    #[cfg(target_os = "windows")]
    WindowsDpapi,
    #[cfg(target_os = "android")]
    AndroidPlaintextFallback,
    Memory,
    FileFallback,
}

#[cfg(any(target_os = "android", test))]
const fn android_plaintext_status_metadata() -> (&'static str, bool) {
    ("plaintext-fallback", false)
}

impl ActiveBackend {
    const fn as_str(self) -> &'static str {
        match self {
            #[cfg(target_os = "linux")]
            Self::SecretService => "secret-service",
            #[cfg(target_os = "macos")]
            Self::MacosKeychain => "macos-keychain",
            #[cfg(target_os = "windows")]
            Self::WindowsDpapi => "windows-dpapi",
            #[cfg(target_os = "android")]
            Self::AndroidPlaintextFallback => android_plaintext_status_metadata().0,
            Self::Memory => "os-keychain",
            Self::FileFallback => "file-0600",
        }
    }

    const fn is_os_keychain(self) -> bool {
        match self {
            #[cfg(target_os = "android")]
            Self::AndroidPlaintextFallback => android_plaintext_status_metadata().1,
            Self::FileFallback => false,
            _ => true,
        }
    }
}

fn memory_store() -> &'static Mutex<HashMap<String, String>> {
    static STORE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn stored_keys_registry() -> &'static Mutex<HashMap<String, ()>> {
    static REG: OnceLock<Mutex<HashMap<String, ()>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Accounts whose [`KEYCHAIN_SENTINEL`] could not be resolved because the keychain was unavailable
/// or failed to answer. Their in-memory value is empty (never the sentinel, so it is never sent as
/// a password), and [`offload_secret`] writes the sentinel back instead of deleting the entry.
fn unresolved_registry() -> &'static Mutex<HashMap<String, ()>> {
    static REG: OnceLock<Mutex<HashMap<String, ()>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

fn set_unresolved(account: &str, unresolved: bool) {
    let mut reg = unresolved_registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if unresolved {
        reg.insert(account.to_owned(), ());
    } else {
        reg.remove(account);
    }
}

fn is_unresolved(account: &str) -> bool {
    unresolved_registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(account)
}

/// Outcome of reading one secret from the credential store.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SecretLookup {
    /// The secret exists and was read.
    Found(String),
    /// The store answered and holds no such secret.
    NotFound,
    /// The store could not be asked or failed (no backend, locked keyring, cancelled prompt,
    /// D-Bus timeout, decryption error): nothing is known about the secret.
    Unavailable,
}

#[cfg(test)]
thread_local! {
    /// Per-test-thread backend, so a test that switches backends never disturbs tests running in
    /// parallel on other threads.
    static TEST_BACKEND_OVERRIDE: std::cell::Cell<Option<ActiveBackend>> =
        const { std::cell::Cell::new(Some(ActiveBackend::Memory)) };
}

#[cfg(test)]
fn set_test_backend_override(backend: ActiveBackend) {
    TEST_BACKEND_OVERRIDE.with(|cell| cell.set(Some(backend)));
}

fn detect_backend() -> ActiveBackend {
    #[cfg(test)]
    if let Some(ov) = TEST_BACKEND_OVERRIDE.with(std::cell::Cell::get) {
        return ov;
    }

    if let Ok(env_mode) = std::env::var("BRULION_KEYCHAIN_BACKEND") {
        match env_mode.trim().to_ascii_lowercase().as_str() {
            "memory" => return ActiveBackend::Memory,
            "disabled" | "file" | "file-0600" => return ActiveBackend::FileFallback,
            _ => {}
        }
    }

    static DETECTED: OnceLock<ActiveBackend> = OnceLock::new();
    *DETECTED.get_or_init(probe_os_backend)
}

fn probe_os_backend() -> ActiveBackend {
    #[cfg(target_os = "linux")]
    {
        let has_dbus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
        if has_dbus && command_exists("secret-tool") {
            return ActiveBackend::SecretService;
        }
        ActiveBackend::FileFallback
    }
    #[cfg(target_os = "macos")]
    {
        if command_exists("security") {
            return ActiveBackend::MacosKeychain;
        }
        ActiveBackend::FileFallback
    }
    #[cfg(target_os = "windows")]
    {
        if command_exists("powershell") {
            return ActiveBackend::WindowsDpapi;
        }
        ActiveBackend::FileFallback
    }
    #[cfg(target_os = "android")]
    {
        ActiveBackend::AndroidPlaintextFallback
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows",
        target_os = "android"
    )))]
    {
        ActiveBackend::FileFallback
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn command_exists(program: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(program);
        if candidate.is_file() {
            return true;
        }
        #[cfg(target_os = "windows")]
        {
            if dir.join(format!("{program}.exe")).is_file() {
                return true;
            }
        }
    }
    false
}

fn scoped_account(scope_path: &Path, logical_key: &str) -> String {
    let scope_hash = fnv1a64_hex(scope_path.to_string_lossy().as_bytes());
    let short_hash = &scope_hash[..12.min(scope_hash.len())];
    format!("{short_hash}:{logical_key}")
}

/// Returns the active OS credential storage backend and number of keys handled in this session.
pub fn status() -> KeychainStatusDto {
    let backend = detect_backend();
    let count = stored_keys_registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len();
    KeychainStatusDto {
        backend: backend.as_str().to_string(),
        available: backend.is_os_keychain(),
        stored_keys: u32::try_from(count).unwrap_or(u32::MAX),
    }
}

/// Offloads a single secret field to the OS keychain on save.
///
/// - When `value` is empty and the field was left unresolved by [`resolve_secret`] (the keychain
///   could not be read), writes [`KEYCHAIN_SENTINEL`] back into `*value` and touches nothing, so a
///   save never deletes a secret it never saw.
/// - When `value` is empty otherwise (an explicit clear), deletes any stored secret for
///   `(scope_path, logical_key)`.
/// - When `value` is non-empty and not already [`KEYCHAIN_SENTINEL`], stores it in the OS keychain
///   and replaces `*value` with [`KEYCHAIN_SENTINEL`] if storage succeeded.
/// - When the OS keychain is unavailable (`FileFallback`), leaves `*value` unchanged so owner-only
///   `0600` `shell-state.json` remains functional without data loss.
pub fn offload_secret(scope_path: &Path, logical_key: &str, value: &mut String) {
    let account = scoped_account(scope_path, logical_key);
    if value.is_empty() {
        if is_unresolved(&account) {
            *value = KEYCHAIN_SENTINEL.to_string();
            return;
        }
        let _ = delete_secret_raw(&account);
        stored_keys_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&account);
        return;
    }
    if value == KEYCHAIN_SENTINEL {
        return;
    }
    // A new value replaces whatever the unreadable entry held.
    set_unresolved(&account, false);
    if store_secret_raw(&account, value) {
        stored_keys_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(account, ());
        *value = KEYCHAIN_SENTINEL.to_string();
    }
}

/// Resolves [`KEYCHAIN_SENTINEL`] back into the live secret string on load.
///
/// - Found: `*value` becomes the secret.
/// - Not found on a working keychain: the stale sentinel is cleared.
/// - Keychain unavailable or failing: `*value` becomes empty so the sentinel is never used as a
///   password, and the field is marked unresolved so [`offload_secret`] keeps the sentinel (and
///   the stored secret) on the next save.
pub fn resolve_secret(scope_path: &Path, logical_key: &str, value: &mut String) {
    if value != KEYCHAIN_SENTINEL {
        return;
    }
    let account = scoped_account(scope_path, logical_key);
    match load_secret_raw(&account) {
        SecretLookup::Found(secret) => {
            set_unresolved(&account, false);
            stored_keys_registry()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(account, ());
            *value = secret;
        }
        SecretLookup::NotFound => {
            log::warn!("keychain entry missing for {logical_key}; clearing stale sentinel");
            set_unresolved(&account, false);
            value.clear();
        }
        SecretLookup::Unavailable => {
            log::warn!(
                "keychain unavailable ({}): cannot read {logical_key}; keeping the stored secret \
                 and treating it as not set until the keychain can be read",
                detect_backend().as_str()
            );
            set_unresolved(&account, true);
            value.clear();
        }
    }
}

fn store_secret_raw(account: &str, secret: &str) -> bool {
    match detect_backend() {
        ActiveBackend::FileFallback => false,
        ActiveBackend::Memory => {
            memory_store()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(account.to_string(), secret.to_string());
            true
        }
        #[cfg(target_os = "linux")]
        ActiveBackend::SecretService => linux_secret_store(account, secret),
        #[cfg(target_os = "macos")]
        ActiveBackend::MacosKeychain => macos_keychain_store(account, secret),
        #[cfg(target_os = "windows")]
        ActiveBackend::WindowsDpapi => windows_dpapi_store(account, secret),
        #[cfg(target_os = "android")]
        ActiveBackend::AndroidPlaintextFallback => android_keystore_store(account, secret),
    }
}

fn load_secret_raw(account: &str) -> SecretLookup {
    match detect_backend() {
        ActiveBackend::FileFallback => SecretLookup::Unavailable,
        ActiveBackend::Memory => memory_store()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(account)
            .cloned()
            .map_or(SecretLookup::NotFound, SecretLookup::Found),
        #[cfg(target_os = "linux")]
        ActiveBackend::SecretService => linux_secret_load(account),
        #[cfg(target_os = "macos")]
        ActiveBackend::MacosKeychain => macos_keychain_load(account),
        #[cfg(target_os = "windows")]
        ActiveBackend::WindowsDpapi => windows_dpapi_load(account),
        #[cfg(target_os = "android")]
        ActiveBackend::AndroidPlaintextFallback => android_keystore_load(account),
    }
}

fn delete_secret_raw(account: &str) -> bool {
    match detect_backend() {
        ActiveBackend::FileFallback => true,
        ActiveBackend::Memory => {
            memory_store()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(account);
            true
        }
        #[cfg(target_os = "linux")]
        ActiveBackend::SecretService => linux_secret_delete(account),
        #[cfg(target_os = "macos")]
        ActiveBackend::MacosKeychain => macos_keychain_delete(account),
        #[cfg(target_os = "windows")]
        ActiveBackend::WindowsDpapi => windows_dpapi_delete(account),
        #[cfg(target_os = "android")]
        ActiveBackend::AndroidPlaintextFallback => android_keystore_delete(account),
    }
}

// ---- Linux: freedesktop Secret Service (`secret-tool`) ------------------------------------------

#[cfg(target_os = "linux")]
fn linux_secret_store(account: &str, secret: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let Ok(mut child) = Command::new("secret-tool")
        .args([
            "store",
            "--label=Brulion",
            "service",
            SERVICE_NAME,
            "account",
            account,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take()
        && stdin.write_all(secret.as_bytes()).is_err()
    {
        let _ = child.kill();
        return false;
    }
    child.wait().is_ok_and(|s| s.success())
}

/// Classifies a credential tool's output: success with text is found, success with nothing is not
/// found, invalid UTF-8 is a failure.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn lookup_from_stdout(stdout: Vec<u8>) -> SecretLookup {
    let Ok(text) = String::from_utf8(stdout) else {
        return SecretLookup::Unavailable;
    };
    let trimmed = text.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() {
        SecretLookup::NotFound
    } else {
        SecretLookup::Found(trimmed.to_string())
    }
}

/// `secret-tool lookup` exits 1 silently when no item matches, and prints an error to `stderr`
/// when the Secret Service fails (locked keyring, dismissed prompt, D-Bus timeout).
#[cfg(any(target_os = "linux", test))]
fn classify_secret_tool_lookup(success: bool, stdout: Vec<u8>, stderr: &[u8]) -> SecretLookup {
    if success {
        return lookup_from_stdout(stdout);
    }
    if stderr.iter().all(u8::is_ascii_whitespace) {
        SecretLookup::NotFound
    } else {
        SecretLookup::Unavailable
    }
}

#[cfg(target_os = "linux")]
fn linux_secret_load(account: &str) -> SecretLookup {
    use std::process::{Command, Stdio};

    let Ok(output) = Command::new("secret-tool")
        .args(["lookup", "service", SERVICE_NAME, "account", account])
        .stdin(Stdio::null())
        .output()
    else {
        return SecretLookup::Unavailable;
    };
    classify_secret_tool_lookup(output.status.success(), output.stdout, &output.stderr)
}

#[cfg(target_os = "linux")]
fn linux_secret_delete(account: &str) -> bool {
    use std::process::{Command, Stdio};

    Command::new("secret-tool")
        .args(["clear", "service", SERVICE_NAME, "account", account])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

// ---- macOS: Keychain (`security -i`) ------------------------------------------------------------

#[cfg(any(target_os = "macos", test))]
fn is_safe_security_input(raw: &str) -> bool {
    !raw.contains(['\n', '\r', '\0'])
}

#[cfg(any(target_os = "macos", test))]
fn escape_security_arg(raw: &str) -> Option<String> {
    if !is_safe_security_input(raw) {
        return None;
    }
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        if ch == '\\' || ch == '"' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    Some(out)
}

#[cfg(any(target_os = "macos", test))]
fn build_macos_security_store_line(service: &str, account: &str, secret: &str) -> Option<String> {
    Some(format!(
        "add-generic-password -U -s {} -a {} -w {}\n",
        escape_security_arg(service)?,
        escape_security_arg(account)?,
        escape_security_arg(secret)?
    ))
}

#[cfg(target_os = "macos")]
fn macos_keychain_store(account: &str, secret: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let Some(cmd_line) = build_macos_security_store_line(SERVICE_NAME, account, secret) else {
        log::warn!("rejecting macOS keychain secret/account containing control newline or NUL");
        return false;
    };
    let Ok(mut child) = Command::new("security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take()
        && stdin.write_all(cmd_line.as_bytes()).is_err()
    {
        let _ = child.kill();
        return false;
    }
    child.wait().is_ok_and(|s| s.success())
}

/// `security find-generic-password` exit code for "the specified item could not be found"
/// (`errSecItemNotFound`).
#[cfg(target_os = "macos")]
const MACOS_SECURITY_ITEM_NOT_FOUND: i32 = 44;

#[cfg(target_os = "macos")]
fn macos_keychain_load(account: &str) -> SecretLookup {
    use std::process::{Command, Stdio};

    if !is_safe_security_input(account) {
        return SecretLookup::Unavailable;
    }
    let Ok(output) = Command::new("security")
        .args([
            "find-generic-password",
            "-w",
            "-s",
            SERVICE_NAME,
            "-a",
            account,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return SecretLookup::Unavailable;
    };
    if output.status.success() {
        lookup_from_stdout(output.stdout)
    } else if output.status.code() == Some(MACOS_SECURITY_ITEM_NOT_FOUND) {
        SecretLookup::NotFound
    } else {
        SecretLookup::Unavailable
    }
}

#[cfg(target_os = "macos")]
fn macos_keychain_delete(account: &str) -> bool {
    use std::process::{Command, Stdio};

    if !is_safe_security_input(account) {
        return false;
    }
    Command::new("security")
        .args(["delete-generic-password", "-s", SERVICE_NAME, "-a", account])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

// ---- Windows: CurrentUser DPAPI -----------------------------------------------------------------

#[cfg(target_os = "windows")]
fn windows_dpapi_file(account: &str) -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let dir = std::path::PathBuf::from(base)
        .join("Brulion")
        .join("keystore");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join(format!("{}.dpapi", fnv1a64_hex(account.as_bytes()))))
}

#[cfg(target_os = "windows")]
fn windows_dpapi_store(account: &str, secret: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let Some(file) = windows_dpapi_file(account) else {
        return false;
    };
    let script = concat!(
        "Add-Type -AssemblyName System.Security; ",
        "$plain = [Console]::In.ReadToEnd(); ",
        "$bytes = [Text.Encoding]::UTF8.GetBytes($plain); ",
        "$enc = [Security.Cryptography.ProtectedData]::Protect($bytes, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser); ",
        "[IO.File]::WriteAllBytes($env:BRULION_DPAPI_PATH, $enc)"
    );
    let Ok(mut child) = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("BRULION_DPAPI_PATH", &file)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take()
        && stdin.write_all(secret.as_bytes()).is_err()
    {
        let _ = child.kill();
        return false;
    }
    child.wait().is_ok_and(|s| s.success())
}

#[cfg(target_os = "windows")]
fn windows_dpapi_load(account: &str) -> SecretLookup {
    use std::process::{Command, Stdio};

    let Some(file) = windows_dpapi_file(account) else {
        return SecretLookup::Unavailable;
    };
    match std::fs::metadata(&file) {
        Ok(meta) if meta.is_file() => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return SecretLookup::NotFound,
        _ => return SecretLookup::Unavailable,
    }
    let script = concat!(
        "Add-Type -AssemblyName System.Security; ",
        "$enc = [IO.File]::ReadAllBytes($env:BRULION_DPAPI_PATH); ",
        "$dec = [Security.Cryptography.ProtectedData]::Unprotect($enc, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser); ",
        "[Console]::Out.Write([Text.Encoding]::UTF8.GetString($dec))"
    );
    let Ok(output) = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("BRULION_DPAPI_PATH", &file)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return SecretLookup::Unavailable;
    };
    if !output.status.success() {
        return SecretLookup::Unavailable;
    }
    match String::from_utf8(output.stdout) {
        Ok(s) if !s.is_empty() => SecretLookup::Found(s),
        Ok(_) => SecretLookup::NotFound,
        Err(_) => SecretLookup::Unavailable,
    }
}

#[cfg(target_os = "windows")]
fn windows_dpapi_delete(account: &str) -> bool {
    let Some(file) = windows_dpapi_file(account) else {
        return true;
    };
    let _ = std::fs::remove_file(file);
    true
}

// ---- Android: private app keystore store --------------------------------------------------------

fn android_data_dir_slot() -> &'static Mutex<Option<std::path::PathBuf>> {
    static DIR: OnceLock<Mutex<Option<std::path::PathBuf>>> = OnceLock::new();
    DIR.get_or_init(|| Mutex::new(None))
}

/// Registers the app-private persistent data directory (e.g. `app.path().app_data_dir()`) at
/// Tauri setup time so Android credential storage uses private app storage (`0700`/`0600`) rather
/// than unset `$HOME` or volatile cache `$TMPDIR`.
pub fn set_android_data_dir(dir: std::path::PathBuf) {
    if !dir.as_os_str().is_empty() {
        *android_data_dir_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(dir);
    }
}

#[cfg(any(target_os = "android", test))]
fn android_keystore_file_in(base: &Path, account: &str) -> Option<std::path::PathBuf> {
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    let dir = base.join(".brulion-keystore");
    if std::fs::create_dir_all(&dir).is_err() {
        return None;
    }
    #[cfg(unix)]
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    Some(dir.join(format!("{}.ks", fnv1a64_hex(account.as_bytes()))))
}

#[cfg(any(target_os = "android", test))]
fn android_keystore_file(account: &str) -> Option<std::path::PathBuf> {
    let base = android_data_dir_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()?;
    android_keystore_file_in(&base, account)
}

#[cfg(any(target_os = "android", test))]
fn android_keystore_store(account: &str, secret: &str) -> bool {
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let Some(file) = android_keystore_file(account) else {
        return false;
    };
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let Ok(mut handle) = opts.open(&file) else {
        return false;
    };
    if handle.write_all(secret.as_bytes()).is_err() {
        return false;
    }
    #[cfg(unix)]
    let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
    true
}

#[cfg(any(target_os = "android", test))]
fn android_keystore_load(account: &str) -> SecretLookup {
    let Some(file) = android_keystore_file(account) else {
        return SecretLookup::Unavailable;
    };
    match std::fs::read_to_string(file) {
        Ok(s) if !s.is_empty() => SecretLookup::Found(s),
        Ok(_) => SecretLookup::NotFound,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => SecretLookup::NotFound,
        Err(_) => SecretLookup::Unavailable,
    }
}

#[cfg(any(target_os = "android", test))]
fn android_keystore_delete(account: &str) -> bool {
    if let Some(file) = android_keystore_file(account) {
        let _ = std::fs::remove_file(file);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn offload_and_resolve_roundtrip_without_plaintext() {
        let scope = PathBuf::from("/tmp/brulion-keychain-test/shell-state.json");
        let mut pw = "super-secret-webdav-pass".to_string();
        offload_secret(&scope, "sync.password", &mut pw);
        assert_eq!(pw, KEYCHAIN_SENTINEL);
        assert_ne!(pw, "super-secret-webdav-pass");

        resolve_secret(&scope, "sync.password", &mut pw);
        assert_eq!(pw, "super-secret-webdav-pass");

        // Clearing removes the entry
        let mut empty = String::new();
        offload_secret(&scope, "sync.password", &mut empty);
        let mut sentinel = KEYCHAIN_SENTINEL.to_string();
        resolve_secret(&scope, "sync.password", &mut sentinel);
        assert!(sentinel.is_empty());
    }

    #[test]
    fn android_keystore_uses_registered_data_dir_with_owner_only_permissions() {
        let tmp = crate::test_support::tempdir().expect("tempdir");
        // Without a registered data dir it must not fall back to volatile TMPDIR.
        *android_data_dir_slot().lock().unwrap() = None;
        assert!(android_keystore_file("acct-unset").is_none());

        set_android_data_dir(tmp.path().to_path_buf());
        assert!(android_keystore_store("acct-1", "android-secret-token"));
        assert_eq!(
            android_keystore_load("acct-1"),
            SecretLookup::Found("android-secret-token".into())
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let ks_dir = tmp.path().join(".brulion-keystore");
            let dir_mode = std::fs::metadata(&ks_dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
            let file = android_keystore_file("acct-1").unwrap();
            let file_mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            assert_eq!(file_mode, 0o600);
        }

        assert!(android_keystore_delete("acct-1"));
        assert_eq!(android_keystore_load("acct-1"), SecretLookup::NotFound);
    }

    #[test]
    fn macos_security_input_rejects_newlines_and_nul() {
        assert!(
            build_macos_security_store_line(
                "io.github.januszbit.brulion",
                "acct:key",
                "safe\"pass\\word"
            )
            .is_some()
        );
        assert!(
            build_macos_security_store_line(
                "io.github.januszbit.brulion",
                "acct:key",
                "bad\ndelete-generic-password"
            )
            .is_none()
        );
        assert!(
            build_macos_security_store_line("io.github.januszbit.brulion", "acct\rkey", "secret")
                .is_none()
        );
        assert!(
            build_macos_security_store_line("io.github.januszbit.brulion", "acct:key", "sec\0ret")
                .is_none()
        );
    }

    #[test]
    fn android_plaintext_fallback_is_not_reported_as_hardware_keychain() {
        // FileFallback and Android plaintext fallback must report available == false.
        assert!(!ActiveBackend::FileFallback.is_os_keychain());
        assert_eq!(
            android_plaintext_status_metadata(),
            ("plaintext-fallback", false)
        );
    }

    /// Restores the `Memory` backend for this test thread even when an assertion fails.
    struct MemoryBackendOnDrop;
    impl Drop for MemoryBackendOnDrop {
        fn drop(&mut self) {
            set_test_backend_override(ActiveBackend::Memory);
        }
    }

    fn sync_state(password: &str, passphrase: &str) -> crate::paths::PersistedVaultState {
        crate::paths::PersistedVaultState {
            sync: Some(crate::paths::PersistedSyncConfig {
                server_url: "https://chmura.example.pl".into(),
                username: "józef".into(),
                password: password.into(),
                e2e_enabled: true,
                e2e_passphrase: passphrase.into(),
                ..crate::paths::PersistedSyncConfig::default()
            }),
            ..crate::paths::PersistedVaultState::default()
        }
    }

    #[test]
    fn unavailable_keychain_on_load_never_deletes_stored_sync_secrets() {
        let _restore = MemoryBackendOnDrop;
        let tmp = crate::test_support::tempdir().expect("tempdir");
        let path = tmp.path().join("shell-state.json");
        let password = "hasło-zażółć-gęślą-jaźń";
        let passphrase = "źdźbło łąki ćma śpi nocą żółwia";

        crate::paths::save_vault_state(&path, &sync_state(password, passphrase)).unwrap();
        let disk = std::fs::read_to_string(&path).unwrap();
        assert!(!disk.contains(password) && !disk.contains(passphrase));

        // One start without a reachable keychain (no D-Bus session: ssh, systemd, `sudo -u`)…
        set_test_backend_override(ActiveBackend::FileFallback);
        let loaded = crate::paths::load_vault_state(&path);
        let sync = loaded.sync.as_ref().expect("sync config");
        // …never hands the sentinel to a consumer as a password…
        assert_ne!(sync.password, KEYCHAIN_SENTINEL);
        assert_ne!(sync.e2e_passphrase, KEYCHAIN_SENTINEL);
        // …and the save that follows keeps the sentinels on disk.
        crate::paths::save_vault_state(&path, &loaded).unwrap();
        let disk: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(disk["sync"]["password"], KEYCHAIN_SENTINEL);
        assert_eq!(disk["sync"]["e2ePassphrase"], KEYCHAIN_SENTINEL);

        // The next start with the keychain back still has both secrets.
        set_test_backend_override(ActiveBackend::Memory);
        let reloaded = crate::paths::load_vault_state(&path);
        let sync = reloaded.sync.expect("sync config");
        assert_eq!(sync.password, password);
        assert_eq!(sync.e2e_passphrase, passphrase);
    }

    #[test]
    fn unavailable_keychain_on_load_never_deletes_integration_secrets() {
        let _restore = MemoryBackendOnDrop;
        let tmp = crate::test_support::tempdir().expect("tempdir");
        let path = tmp.path().join("shell-state.json");
        let token = "ghp_żółć-token";
        let st_key = "klucz-syncthing-ąę";
        let integrations = crate::paths::PersistedIntegrationsState {
            github: Some(crate::paths::PersistedGitHubConfig {
                token: token.into(),
                ..crate::paths::PersistedGitHubConfig::default()
            }),
            syncthing: Some(crate::paths::PersistedSyncthingConfig {
                api_url: "http://127.0.0.1:8384".into(),
                api_key: st_key.into(),
                folder_id: "notatki".into(),
            }),
            ..crate::paths::PersistedIntegrationsState::default()
        };
        crate::paths::save_integrations_state(&path, &integrations).unwrap();

        set_test_backend_override(ActiveBackend::FileFallback);
        let loaded = crate::paths::load_integrations_state(&path);
        assert_ne!(loaded.github.as_ref().unwrap().token, KEYCHAIN_SENTINEL);
        assert_ne!(
            loaded.syncthing.as_ref().unwrap().api_key,
            KEYCHAIN_SENTINEL
        );
        crate::paths::save_integrations_state(&path, &loaded).unwrap();

        set_test_backend_override(ActiveBackend::Memory);
        let reloaded = crate::paths::load_integrations_state(&path);
        assert_eq!(reloaded.github.unwrap().token, token);
        assert_eq!(reloaded.syncthing.unwrap().api_key, st_key);
    }

    #[test]
    fn missing_entry_on_working_keychain_clears_the_stale_sentinel() {
        let scope = PathBuf::from("/tmp/brulion-keychain-test/missing/shell-state.json");
        let mut value = KEYCHAIN_SENTINEL.to_string();
        resolve_secret(&scope, "sync.password", &mut value);
        assert!(value.is_empty());
        // Saving the cleared field writes nothing back: no sentinel is kept for it.
        offload_secret(&scope, "sync.password", &mut value);
        assert!(value.is_empty());
    }

    #[test]
    fn explicit_clear_on_working_keychain_deletes_the_entry() {
        let tmp = crate::test_support::tempdir().expect("tempdir");
        let path = tmp.path().join("shell-state.json");
        crate::paths::save_vault_state(&path, &sync_state("stare-hasło", "stara fraza ąę"))
            .unwrap();
        let mut loaded = crate::paths::load_vault_state(&path);
        let sync = loaded.sync.as_mut().unwrap();
        assert_eq!(sync.password, "stare-hasło");
        sync.password.clear();
        crate::paths::save_vault_state(&path, &loaded).unwrap();

        let disk = std::fs::read_to_string(&path).unwrap();
        assert!(!disk.contains("\"password\""), "{disk}");
        let account = scoped_account(&path, "sync.password");
        assert_eq!(load_secret_raw(&account), SecretLookup::NotFound);
        let reloaded = crate::paths::load_vault_state(&path).sync.unwrap();
        assert!(reloaded.password.is_empty());
        assert_eq!(reloaded.e2e_passphrase, "stara fraza ąę");
    }

    #[test]
    fn secret_tool_failure_with_an_error_is_unavailable_not_missing() {
        assert_eq!(
            classify_secret_tool_lookup(true, b"ha\xc5\x82o\n".to_vec(), b""),
            SecretLookup::Found("hało".into())
        );
        // No matching item: exit 1, nothing printed.
        assert_eq!(
            classify_secret_tool_lookup(false, Vec::new(), b""),
            SecretLookup::NotFound
        );
        // Locked keyring / dismissed prompt / D-Bus timeout: exit 1 with an error.
        assert_eq!(
            classify_secret_tool_lookup(false, Vec::new(), b"secret-tool: Cannot prompt\n"),
            SecretLookup::Unavailable
        );
        assert_eq!(
            classify_secret_tool_lookup(true, vec![0xff, 0xfe], b""),
            SecretLookup::Unavailable
        );
    }

    #[test]
    fn new_value_typed_while_keychain_unavailable_replaces_the_unresolved_entry() {
        let _restore = MemoryBackendOnDrop;
        let scope = PathBuf::from("/tmp/brulion-keychain-test/retyped/shell-state.json");
        let mut value = "pierwsze-hasło".to_string();
        offload_secret(&scope, "ai.api_key", &mut value);
        assert_eq!(value, KEYCHAIN_SENTINEL);

        set_test_backend_override(ActiveBackend::FileFallback);
        resolve_secret(&scope, "ai.api_key", &mut value);
        assert!(value.is_empty());
        value = "nowe-hasło-żółw".into();
        offload_secret(&scope, "ai.api_key", &mut value);
        // No keychain to store it in: the user's new value stays in the 0600 file.
        assert_eq!(value, "nowe-hasło-żółw");
        // …and a later explicit clear is no longer blocked by the old unresolved mark.
        let mut cleared = String::new();
        offload_secret(&scope, "ai.api_key", &mut cleared);
        assert!(cleared.is_empty());
    }
}
