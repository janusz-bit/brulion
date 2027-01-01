//! Shared external Blood & `wasm-ld` toolchain discovery and `package.blood` capability audit.
//!
//! Used by both `brulion-cli` (`plugin check`, `plugin test`, `plugin apply`, `app load --project`)
//! and `src-tauri` (optional Desktop Blood Scratch / REPL).
//!
//! Security & honesty invariants:
//! - Never spawns a shell (`Command::new` directly with validated executable paths).
//! - Rejects control characters and shell metacharacters in configured binary paths.
//! - On Android, iOS, and Browser WASM (`wasm32`), or whenever `blood` or `wasm-ld` is missing,
//!   returns an explicit structured [`BLOOD_TOOLCHAIN_UNAVAILABLE_CODE`] error — never a stub.
//! - When an explicit configured path (`bloodToolchainPath`) or env override (`BLOOD_BIN` /
//!   `BLOOD_WASM_LD`) is non-empty and missing/invalid, fails closed instead of silently falling
//!   back to another binary on `PATH`.

use std::fmt;
#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios")
))]
use std::path::Path;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Stable structured error code when the external Blood compiler or `wasm-ld` linker is unavailable.
pub const BLOOD_TOOLCHAIN_UNAVAILABLE_CODE: &str = "blood_toolchain_unavailable";

/// Resolved executable paths for the external Blood + `wasm-ld` toolchain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BloodToolchainPaths {
    pub blood_bin: PathBuf,
    pub wasm_ld: PathBuf,
    pub blood_version: Option<String>,
}

/// Serializable probe status for UI settings / RPC / CLI reporting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BloodToolchainStatus {
    pub available: bool,
    pub platform: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blood_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blood_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm_ld_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

/// Structured toolchain discovery error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BloodToolchainError {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blood_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm_ld_path: Option<String>,
}

impl BloodToolchainError {
    pub fn unavailable(message: impl Into<String>) -> Self {
        Self {
            code: BLOOD_TOOLCHAIN_UNAVAILABLE_CODE.to_owned(),
            message: message.into(),
            blood_path: None,
            wasm_ld_path: None,
        }
    }
}

impl fmt::Display for BloodToolchainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for BloodToolchainError {}

/// Current platform tag for status reporting.
pub fn current_toolchain_platform() -> &'static str {
    if cfg!(target_arch = "wasm32") {
        "wasm"
    } else if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else {
        std::env::consts::OS
    }
}

/// Rejects control characters and shell metacharacters in an executable path string.
pub fn contains_forbidden_path_chars(raw: &str) -> bool {
    raw.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                ';' | '|'
                    | '&'
                    | '$'
                    | '`'
                    | '<'
                    | '>'
                    | '('
                    | ')'
                    | '{'
                    | '}'
                    | '*'
                    | '?'
                    | '\''
                    | '"'
            )
    })
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios")
))]
fn is_executable_regular_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Validates that `raw` is a clean executable regular file path (no shell metacharacters, no
/// control characters, exists on disk, and is executable).
#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios")
))]
pub fn validate_executable_path(raw: &str) -> Result<PathBuf, BloodToolchainError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(BloodToolchainError::unavailable("executable path is empty"));
    }
    if contains_forbidden_path_chars(trimmed) {
        return Err(BloodToolchainError::unavailable(format!(
            "executable path contains forbidden shell or control characters: {trimmed}"
        )));
    }
    let path = PathBuf::from(trimmed);
    if !is_executable_regular_file(&path) {
        return Err(BloodToolchainError::unavailable(format!(
            "executable not found or not runnable: {trimmed}"
        )));
    }
    Ok(path)
}

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
pub fn validate_executable_path(_raw: &str) -> Result<PathBuf, BloodToolchainError> {
    Err(BloodToolchainError::unavailable(
        "Blood toolchain execution is only supported on desktop platforms.",
    ))
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios")
))]
fn find_on_path(binary_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let candidates: Vec<String> = if cfg!(windows) {
        vec![format!("{binary_name}.exe"), binary_name.to_owned()]
    } else {
        vec![binary_name.to_owned()]
    };
    for dir in std::env::split_paths(&path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for name in &candidates {
            let full = dir.join(name);
            if is_executable_regular_file(&full) {
                return Some(full);
            }
        }
    }
    None
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios")
))]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Discovers the external `blood` compiler binary in strict precedence order:
/// 1. Explicit `configured_path` (fails closed if non-empty and missing/invalid).
/// 2. `BLOOD_BIN` environment variable (fails closed if non-empty and missing/invalid).
/// 3. `PATH` lookup (`blood` / `blood.exe`).
/// 4. `$HOME/.local/blood/blood` (or `$USERPROFILE/.local/blood/blood.exe`).
#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios")
))]
pub fn discover_blood_binary(
    configured_path: Option<&str>,
) -> Result<PathBuf, BloodToolchainError> {
    if let Some(raw) = configured_path.map(str::trim).filter(|s| !s.is_empty()) {
        return validate_executable_path(raw).map_err(|mut err| {
            err.blood_path = Some(raw.to_owned());
            err
        });
    }
    if let Ok(env_bin) = std::env::var("BLOOD_BIN") {
        let trimmed = env_bin.trim();
        if !trimmed.is_empty() {
            return validate_executable_path(trimmed).map_err(|mut err| {
                err.blood_path = Some(trimmed.to_owned());
                err
            });
        }
    }
    if let Some(found) = find_on_path("blood") {
        return Ok(found);
    }
    if let Some(home) = home_dir() {
        let default_name = if cfg!(windows) { "blood.exe" } else { "blood" };
        let local = home.join(".local").join("blood").join(default_name);
        if is_executable_regular_file(&local) {
            return Ok(local);
        }
    }
    Err(BloodToolchainError::unavailable(
        "Blood compiler (`blood`) was not found. Configure bloodToolchainPath, set BLOOD_BIN, install `blood` on PATH, or place it in ~/.local/blood/blood.",
    ))
}

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
pub fn discover_blood_binary(
    _configured_path: Option<&str>,
) -> Result<PathBuf, BloodToolchainError> {
    Err(BloodToolchainError::unavailable(
        "Blood Scratch / REPL and local Blood compilation require the desktop app with an external Blood toolchain.",
    ))
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios")
))]
fn find_wasm_ld_under_sysroot(sysroot: &Path) -> Option<PathBuf> {
    let rustlib = sysroot.join("lib").join("rustlib");
    let entries = std::fs::read_dir(&rustlib).ok()?;
    let bin_name = if cfg!(windows) {
        "wasm-ld.exe"
    } else {
        "wasm-ld"
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    for target_dir in dirs {
        for candidate in [
            target_dir.join("bin").join("gcc-ld").join(bin_name),
            target_dir.join("bin").join(bin_name),
        ] {
            if is_executable_regular_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Discovers `wasm-ld` in strict precedence order:
/// 1. `BLOOD_WASM_LD` environment variable (fails closed if non-empty and missing/invalid).
/// 2. `PATH` lookup (`wasm-ld` / `wasm-ld.exe`).
/// 3. Rustup sysroot (`rustc --print sysroot` or `$RUSTUP_HOME` / `~/.rustup`
///    `lib/rustlib/*/bin/gcc-ld/wasm-ld`).
#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios")
))]
pub fn discover_wasm_ld() -> Result<PathBuf, BloodToolchainError> {
    if let Ok(env_ld) = std::env::var("BLOOD_WASM_LD") {
        let trimmed = env_ld.trim();
        if !trimmed.is_empty() {
            return validate_executable_path(trimmed).map_err(|mut err| {
                err.wasm_ld_path = Some(trimmed.to_owned());
                err
            });
        }
    }
    if let Some(found) = find_on_path("wasm-ld") {
        return Ok(found);
    }
    // Check active rustc sysroot if `rustc` is on PATH.
    if let Some(rustc) = find_on_path("rustc")
        && let Ok(out) = std::process::Command::new(rustc)
            .args(["--print", "sysroot"])
            .output()
        && out.status.success()
    {
        let sysroot_str = String::from_utf8_lossy(&out.stdout);
        let trimmed = sysroot_str.trim();
        if !trimmed.is_empty()
            && let Some(found) = find_wasm_ld_under_sysroot(Path::new(trimmed))
        {
            return Ok(found);
        }
    }
    // Fallback: scan rustup toolchains directory.
    let rustup_home = std::env::var_os("RUSTUP_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".rustup")));
    if let Some(rh) = rustup_home
        && let Ok(entries) = std::fs::read_dir(rh.join("toolchains"))
    {
        let mut toolchains: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        toolchains.sort();
        for tc in toolchains {
            if let Some(found) = find_wasm_ld_under_sysroot(&tc) {
                return Ok(found);
            }
        }
    }
    Err(BloodToolchainError::unavailable(
        "WebAssembly linker (`wasm-ld`) was not found. Set BLOOD_WASM_LD, install `lld`/`wasm-ld` on PATH, or install a Rust toolchain providing rustlib/*/bin/gcc-ld/wasm-ld.",
    ))
}

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
pub fn discover_wasm_ld() -> Result<PathBuf, BloodToolchainError> {
    Err(BloodToolchainError::unavailable(
        "WebAssembly linker (`wasm-ld`) is only available on desktop platforms.",
    ))
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios")
))]
fn query_blood_version(blood_bin: &Path) -> Option<String> {
    let out = std::process::Command::new(blood_bin)
        .arg("--version")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next()?.trim();
    if first.is_empty() {
        None
    } else {
        Some(first.chars().take(120).collect())
    }
}

/// Discovers both `blood` and `wasm-ld`, returning structured `blood_toolchain_unavailable` if
/// either component is missing or invalid.
pub fn discover_blood_toolchain(
    configured_blood_path: Option<&str>,
) -> Result<BloodToolchainPaths, BloodToolchainError> {
    let blood_bin = discover_blood_binary(configured_blood_path)?;
    let wasm_ld = discover_wasm_ld().map_err(|mut err| {
        err.blood_path = Some(blood_bin.to_string_lossy().into_owned());
        err
    })?;
    #[cfg(all(
        not(target_arch = "wasm32"),
        not(target_os = "android"),
        not(target_os = "ios")
    ))]
    let blood_version = query_blood_version(&blood_bin);
    #[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
    let blood_version = None;

    Ok(BloodToolchainPaths {
        blood_bin,
        wasm_ld,
        blood_version,
    })
}

/// Probes the local Blood + `wasm-ld` toolchain and returns a serializable status DTO.
pub fn probe_blood_toolchain(configured_blood_path: Option<&str>) -> BloodToolchainStatus {
    let platform = current_toolchain_platform().to_owned();
    match discover_blood_toolchain(configured_blood_path) {
        Ok(paths) => BloodToolchainStatus {
            available: true,
            platform,
            blood_path: Some(paths.blood_bin.to_string_lossy().into_owned()),
            blood_version: paths.blood_version,
            wasm_ld_path: Some(paths.wasm_ld.to_string_lossy().into_owned()),
            error_code: None,
            error_message: None,
        },
        Err(err) => BloodToolchainStatus {
            available: false,
            platform,
            blood_path: err.blood_path,
            blood_version: None,
            wasm_ld_path: err.wasm_ld_path,
            error_code: Some(err.code),
            error_message: Some(err.message),
        },
    }
}

/// Strips `//` line comments and `/* ... */` block comments from Blood source text (preserving
/// string literals) so static `package.blood` parsing cannot be spoofed by commented-out tokens.
fn strip_blood_comments(src: &str) -> String {
    let bytes = src.as_bytes();
    let n = bytes.len();
    let mut out = String::with_capacity(n);
    let mut i = 0;
    while i < n {
        if bytes[i] == b'"' {
            out.push('"');
            i += 1;
            while i < n {
                let ch = src[i..].chars().next().unwrap_or('\0');
                out.push(ch);
                i += ch.len_utf8();
                if ch == '\\' && i < n {
                    let next = src[i..].chars().next().unwrap_or('\0');
                    out.push(next);
                    i += next.len_utf8();
                    continue;
                }
                if ch == '"' {
                    break;
                }
            }
            continue;
        }
        if bytes[i] == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            i += 2;
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < n && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(n);
            continue;
        }
        let ch = src[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Parses the `caps: [...]` field from a `package.blood` manifest (ignoring `test_caps: [...]`
/// and comments). Returns normalized capability tokens (leading `.` and quotes stripped).
///
/// Fails closed if `caps:` has malformed/unterminated syntax.
pub fn parse_blood_package_caps(package_blood_src: &str) -> Result<Vec<String>, String> {
    let cleaned = strip_blood_comments(package_blood_src);
    let bytes = cleaned.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    let mut caps = Vec::new();
    let mut in_string = false;

    while i < n {
        if bytes[i] == b'"' {
            in_string = !in_string;
            i += 1;
            continue;
        }
        if in_string {
            if bytes[i] == b'\\' && i + 1 < n {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        // Match standalone identifier `caps` (not `test_caps` or `foo_caps`).
        if cleaned[i..].starts_with("caps") {
            let prev_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let after = i + 4;
            let next_ok =
                after >= n || !(bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_');
            if prev_ok && next_ok {
                let mut j = after;
                while j < n && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < n && bytes[j] == b':' {
                    j += 1;
                    while j < n && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j >= n || bytes[j] != b'[' {
                        return Err(
                            "malformed `caps:` field in package.blood (expected `[...]`)"
                                .to_owned(),
                        );
                    }
                    j += 1;
                    let start = j;
                    let mut depth = 1usize;
                    let mut q = false;
                    while j < n && depth > 0 {
                        let b = bytes[j];
                        if b == b'"' {
                            q = !q;
                        } else if q && b == b'\\' && j + 1 < n {
                            j += 2;
                            continue;
                        } else if !q {
                            if b == b'[' {
                                depth += 1;
                            } else if b == b']' {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                        }
                        j += 1;
                    }
                    if depth != 0 {
                        return Err("unterminated `caps: [...]` array in package.blood".to_owned());
                    }
                    let inner = &cleaned[start..j];
                    for raw_tok in inner.split(|c: char| c == ',' || c.is_whitespace()) {
                        let tok = raw_tok
                            .trim()
                            .trim_matches('"')
                            .trim_start_matches('.')
                            .trim();
                        if !tok.is_empty() {
                            caps.push(tok.to_owned());
                        }
                    }
                    i = j + 1;
                    continue;
                }
            }
        }
        i += 1;
    }

    Ok(caps)
}

/// Validates static `package.blood` `caps: [...]` against `granted_permissions` (fail-closed).
///
/// Freestanding WASM plugins should declare `caps: []`. Any static cap present in `package.blood`
/// must map via [`crate::abi::canonical_cap_permission`] to a permission present in
/// `granted_permissions`; unmapped OS capabilities (e.g. `.Fs`, `.Net`, `.Process`, `.Env`,
/// `.Clock`) or unapproved permissions are rejected.
pub fn validate_blood_package_caps(
    package_blood_src: &str,
    granted_permissions: &[String],
) -> Result<Vec<String>, String> {
    let caps = parse_blood_package_caps(package_blood_src)?;
    let granted: std::collections::BTreeSet<String> = granted_permissions
        .iter()
        .map(|p| p.trim().to_ascii_lowercase())
        .collect();
    for cap in &caps {
        match crate::abi::canonical_cap_permission(cap) {
            Some(perm) if granted.contains(perm) => {}
            Some(perm) => {
                return Err(format!(
                    "package.blood declares static capability `{cap}` requiring unapproved permission `{perm}`"
                ));
            }
            None => {
                return Err(format!(
                    "package.blood declares disallowed static capability `{cap}` (WASM plugins must use `caps: []` and host imports)"
                ));
            }
        }
    }
    Ok(caps)
}
