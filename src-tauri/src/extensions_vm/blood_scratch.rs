//! Optional Desktop Blood Scratch / REPL compiler and sandboxed `wasmi` executor.
//!
//! Security & honesty invariants:
//! - On Android (`#[cfg(target_os = "android")]`), iOS, or desktop hosts where `blood` or
//!   `wasm-ld` is absent, unconditionally returns `status: "blood_toolchain_unavailable"` —
//!   zero stubs or fake successes.
//! - Uses a private owner-only cache directory `<app_cache_dir>/blood-scratch/<pid>-<seq>/`
//!   (`0o700` on Unix, symlink-refused on both parent and session directory, never in `/tmp` or
//!   the synced vault), cleaned on reset, vault switch, and drop; stale dirs swept on startup.
//! - Launches `blood` via direct `Command::new` argv (no shell) with `BLOOD_CPU=-mno-simd128`
//!   and `BLOOD_WASM_LD`, enforcing a 15s compile wall-clock timeout (killing the child on
//!   expiry) and a 256 KiB stdout/stderr cap.
//! - Relinks and audits every compiled module via `relink_brulion_wasm_imports` (zero-WASI gate)
//!   before running inside an isolated `WasmEngine` with `timeout_ms = 2000`, `64 MiB` linear
//!   memory, and read-only permissions by default (`allow_write: true` grants `["write"]` only —
//!   never `ai` or `app`).
//! - Failed snippets never poison `BloodScratchSession::definitions`.

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::cell::RefCell;
use std::fs;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::process::{Command, Stdio};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::rc::Rc;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::sync::Arc;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::thread;
use std::time::{Duration, Instant};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use brulion_extensions::{Status, VariantMap};
use brulion_wasm_plugins::BLOOD_TOOLCHAIN_UNAVAILABLE_CODE;
#[cfg(any(target_os = "android", target_os = "ios"))]
use brulion_wasm_plugins::current_toolchain_platform;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use brulion_wasm_plugins::{
    MAX_WASM_BYTES, WasmEngine, WasmLimits, WasmPlugin, discover_blood_toolchain,
    probe_blood_toolchain, relink_brulion_wasm_imports,
};
use serde_json::Value as JsonValue;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use super::CONSOLE_EXT_ID;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use super::calls::CallCapture;
use super::convert::elapsed_ms_since;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use super::convert::variant_to_serde_json;
use super::dto::{BloodToolchainStatusDto, ExtConsoleResultDto};
use super::session::VmSession;

/// Hard wall-clock limit for `blood build` compilation (15 seconds).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) const SCRATCH_COMPILE_TIMEOUT: Duration = Duration::from_secs(15);

/// Maximum compiler stdout/stderr bytes captured per scratch build (256 KiB).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) const MAX_COMPILE_OUTPUT_BYTES: usize = 256 * 1024;

/// Hard execution timeout threshold for Blood Scratch `wasmi` evaluation (2000 ms).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) const SCRATCH_EXEC_TIMEOUT_MS: u64 = 2000;

/// Instruction fuel cap for Blood Scratch `wasmi` evaluation.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) const SCRATCH_WASM_FUEL: u64 = 100_000_000;

/// Linear memory cap for Blood Scratch `wasmi` evaluation (64 MiB).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) const SCRATCH_WASM_MEMORY_BYTES: usize = 64 << 20;

/// Table element cap for Blood Scratch `wasmi` evaluation.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) const SCRATCH_WASM_TABLE_ELEMENTS: usize = 10_000;

/// Maximum retained definitions in one Blood Scratch session to prevent unbounded growth.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const MAX_SCRATCH_DEFINITIONS: usize = 128;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
static SCRATCH_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

/// Probes whether the external Blood + `wasm-ld` toolchain is available on this platform/device.
pub fn probe_blood_status(configured_blood_path: Option<&str>) -> BloodToolchainStatusDto {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = configured_blood_path;
        BloodToolchainStatusDto {
            available: false,
            platform: current_toolchain_platform().to_owned(),
            blood_path: None,
            blood_version: None,
            wasm_ld_path: None,
            error_code: Some(BLOOD_TOOLCHAIN_UNAVAILABLE_CODE.to_owned()),
            error: Some(
                "Blood Scratch / REPL requires the desktop app with an external Blood toolchain."
                    .to_owned(),
            ),
        }
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let status = probe_blood_toolchain(configured_blood_path);
        BloodToolchainStatusDto {
            available: status.available,
            platform: status.platform,
            blood_path: status.blood_path,
            blood_version: status.blood_version,
            wasm_ld_path: status.wasm_ld_path,
            error_code: status.error_code,
            error: status.error_message,
        }
    }
}

/// Ensures `dir` exists as a real non-symlink directory with owner-only `0o700` permissions on
/// Unix. Fails closed if `dir` is a symlink or a regular file.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) fn ensure_private_dir(dir: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "Refusing to use symlinked Blood Scratch directory: {}",
                dir.display()
            ));
        }
        if !meta.is_dir() {
            return Err(format!(
                "Blood Scratch path is not a directory: {}",
                dir.display()
            ));
        }
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)
                .map_err(|e| {
                    format!(
                        "Cannot create private Blood Scratch directory {}: {e}",
                        dir.display()
                    )
                })?;
        }
        #[cfg(not(unix))]
        {
            fs::create_dir_all(dir).map_err(|e| {
                format!(
                    "Cannot create Blood Scratch directory {}: {e}",
                    dir.display()
                )
            })?;
        }
    }

    let meta = fs::symlink_metadata(dir)
        .map_err(|e| format!("Cannot stat Blood Scratch directory {}: {e}", dir.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(format!(
            "Refusing unsafe Blood Scratch directory: {}",
            dir.display()
        ));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|e| {
            format!(
                "Cannot set 0700 permissions on Blood Scratch directory {}: {e}",
                dir.display()
            )
        })?;
    }

    Ok(())
}

/// Sweeps stale `<pid>-<seq>` scratch directories under `<cache_base>/blood-scratch/` left behind
/// by crashed or previous processes. Refuses to follow symlinks.
pub fn sweep_stale_scratch_dirs(cache_base: &Path) {
    let root = cache_base.join("blood-scratch");
    let Ok(meta) = fs::symlink_metadata(&root) else {
        return;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return;
    }
    let current_pid = std::process::id();
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(entry_meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if entry_meta.file_type().is_symlink() || !entry_meta.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some((pid_str, _seq)) = name.split_once('-') else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        if pid == current_pid {
            continue;
        }
        let stale = is_pid_stale(pid, &entry_meta);
        if stale {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

fn is_pid_stale(pid: u32, meta: &fs::Metadata) -> bool {
    #[cfg(target_os = "linux")]
    {
        let _ = meta;
        !Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        meta.modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(3600))
    }
}

/// Session-scoped Blood Scratch state kept in memory on [`VmSession`].
/// Cleans up its private cache directory on reset, vault switch, and drop.
#[derive(Debug, Default)]
pub(super) struct BloodScratchSession {
    pub(super) definitions: Vec<String>,
    pub(super) eval_seq: u64,
    pub(super) session_dir: Option<PathBuf>,
}

impl BloodScratchSession {
    /// Clears accumulated definitions and deletes the private scratch cache directory.
    pub(super) fn reset(&mut self) {
        self.definitions.clear();
        self.eval_seq = 0;
        if let Some(dir) = self.session_dir.take() {
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// Lazily provisions `<cache_base>/blood-scratch/<pid>-<seq>/` with `0o700` and symlink
    /// refusal.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(super) fn ensure_session_dir(&mut self, cache_base: &Path) -> Result<PathBuf, String> {
        if let Some(existing) = &self.session_dir {
            ensure_private_dir(existing)?;
            return Ok(existing.clone());
        }
        let parent = cache_base.join("blood-scratch");
        ensure_private_dir(&parent)?;
        let seq = SCRATCH_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = parent.join(format!("{}-{seq}", std::process::id()));
        ensure_private_dir(&dir)?;
        self.session_dir = Some(dir.clone());
        Ok(dir)
    }
}

impl Drop for BloodScratchSession {
    fn drop(&mut self) {
        if let Some(dir) = self.session_dir.take() {
            let _ = fs::remove_dir_all(&dir);
        }
    }
}

/// Returns `true` when `snippet` is a top-level Blood declaration (`fn`, `struct`, `enum`,
/// `const`, `type`) rather than a statement/expression to evaluate inside `scratch_eval()`.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) fn is_top_level_blood_definition(snippet: &str) -> bool {
    let trimmed = snippet.trim_start();
    const PREFIXES: &[&str] = &[
        "fn ",
        "pub fn ",
        "struct ",
        "pub struct ",
        "enum ",
        "pub enum ",
        "const ",
        "pub const ",
        "type ",
        "pub type ",
    ];
    PREFIXES.iter().any(|p| trimmed.starts_with(p))
}

/// Valid plugin id used inside the isolated Blood Scratch `WasmEngine` (must satisfy
/// `brulion_wasm_plugins::is_valid_plugin_id`).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) const SCRATCH_PLUGIN_ID: &str = "blood-scratch";

/// Builds the freestanding Blood scratch package files (`package.blood` and `scratch.blood`)
/// wrapping accumulated `definitions` plus the current `snippet`.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) fn generate_scratch_package(
    definitions: &[String],
    snippet: &str,
    allow_write: bool,
) -> (String, String, bool) {
    let is_def = is_top_level_blood_definition(snippet);
    let perms_json = if allow_write { r#"["write"]"# } else { "[]" };
    let manifest_escaped = format!(
        r#"{{"abiVersion":2,"id":"{SCRATCH_PLUGIN_ID}","name":"Blood Scratch","version":"0.1.0","sourceLang":"blood","declaredCaps":{perms_json},"permissions":{perms_json},"commands":[{{"name":"eval","label":"Scratch Eval","palette":false}}]}}"#
    )
    .replace('\\', "\\\\")
    .replace('"', "\\\"");

    let package_blood = r#"Package {
    name: "brulion_scratch"
    version: "0.1.0"
    caps: []
    ffi: Ffi {
        symbols: [
            "brulion_abi_version"
            "brulion_alloc"
            "brulion_dealloc"
            "brulion_manifest"
            "brulion_call"
            "brulion_dispose"
        ]
        common: Link {
            ld_flags: [
                "--allow-undefined"
                "--export-memory"
            ]
        }
    }
}
"#
    .to_owned();

    let mut defs_block = String::new();
    for def in definitions {
        defs_block.push_str(def);
        defs_block.push('\n');
    }
    let eval_body = if is_def {
        defs_block.push_str(snippet);
        defs_block.push('\n');
        r#""ok""#.to_owned()
    } else {
        snippet.trim().to_owned()
    };

    let write_helpers = if allow_write {
        r#"
pub fn BrulionApi.write(_api: BrulionApi, page: str, content: str) -> str needs { WasmBrulionHost } {
    host_call_json("write", "{\"page\":${json_quote(page)},\"content\":${json_quote(content)}}")
}

pub fn BrulionApi.append_journal(_api: BrulionApi, date: str, markdown: str) -> str needs { WasmBrulionHost } {
    host_call_json("appendToJournal", "{\"date\":${json_quote(date)},\"markdown\":${json_quote(markdown)}}")
}
"#
    } else {
        ""
    };

    let scratch_blood = format!(
        r#"namespace brulion_scratch

pub const ABI_VERSION_V2: i32 = 2i32
pub const GUEST_ALLOC_ALIGN: i32 = 16i32
pub const MAX_IPC_BYTES: u64 = 16777216u64
pub const HOST_STATUS_OK: u32 = 0u32

pub extern service WasmBrulionHost {{
    fn host_call(op: [u8], args: [u8]) -> i64 = "host_call"
    fn host_read_result(mut dst: [u8]) -> i32 = "host_read_result"
}}

pub extern service BloodRtAlloc {{
    fn alloc(size: i32, align: i32) -> i32 = "blood_alloc"
    fn free(ptr: i32, size: i32) = "blood_free"
}}

fn pack_u32_pair(high: u32, low: u32) -> i64 {{
    ((high.to_u64() << 32u64) | low.to_u64()).to_i64()
}}

fn unpack_u32_pair(packed: i64) -> (u32, u32) {{
    let bits = packed.to_u64()
    ((bits >> 32u64).to_u32(), (bits & 0xFFFFFFFFu64).to_u32())
}}

fn read_guest_utf8(ptr: i32, len: i32) -> str needs {{ std.Unsafe }} {{
    if ptr <= 0i32 || len <= 0i32 {{
        return ""
    }}
    let n = len.to_u64()
    if n > MAX_IPC_BYTES {{
        return ""
    }}
    let src = std.ffi.Ptr.from_raw<u8>(ptr.to_u32().to_u64())
    let out = std.bytes.Bytes.with_capacity(n)
    for i in 0..n {{
        out.push_byte(src.read_at(i))
    }}
    std.bytes.Bytes.into_str_lossy(move out)
}}

fn leak_guest_str(text: str) -> i64 needs {{ BloodRtAlloc, std.Unsafe }} {{
    let raw: [u8] = text
    let n = raw.len()
    if n == 0u64 || n > MAX_IPC_BYTES {{
        return 0i64
    }}
    let ptr = BloodRtAlloc.alloc(n.to_i32(), GUEST_ALLOC_ALIGN)
    if ptr <= 0i32 {{
        return 0i64
    }}
    let dst = std.ffi.MutPtr.from_raw<u8>(ptr.to_u32().to_u64())
    for i in 0..n {{
        dst.write_at(i, raw[i])
    }}
    pack_u32_pair(ptr.to_u32(), n.to_u32())
}}

pub fn host_call_json(op: str, args_json: str) -> str needs {{ WasmBrulionHost }} {{
    let op_bytes: [u8] = op
    let args_str = if args_json.is_empty() {{ "{{}}" }} else {{ args_json }}
    let args_bytes: [u8] = args_str
    let packed = WasmBrulionHost.host_call(op_bytes, args_bytes)
    let (status, len_u32) = unpack_u32_pair(packed)
    let len = len_u32.to_u64()
    if status != HOST_STATUS_OK || len == 0u64 || len > MAX_IPC_BYTES {{
        return ""
    }}
    let buf = std.bytes.Bytes.zeroed(len)
    let copied = WasmBrulionHost.host_read_result(mut buf.slice_mut(0u64, len))
    if copied <= 0i32 {{
        return ""
    }}
    let actual = std.num.min<u64>(copied.to_u64(), len)
    buf.truncate(actual)
    std.bytes.Bytes.into_str_lossy(move buf)
}}

pub fn json_quote(s: str) -> str {{
    std.json.Value.String(s).encode()
}}

@derive(Copy)
pub struct BrulionApi {{}}

pub fn BrulionApi.today(_api: BrulionApi) -> str needs {{ WasmBrulionHost }} {{
    host_call_json("today", "{{}}")
}}

pub fn BrulionApi.pages(_api: BrulionApi) -> str needs {{ WasmBrulionHost }} {{
    host_call_json("pages", "{{}}")
}}

pub fn BrulionApi.read(_api: BrulionApi, page: str) -> str needs {{ WasmBrulionHost }} {{
    host_call_json("read", "{{\"name\":${{json_quote(page)}}}}")
}}

pub fn BrulionApi.search(_api: BrulionApi, q: str, limit: i32) -> str needs {{ WasmBrulionHost }} {{
    host_call_json("search", "{{\"query\":${{json_quote(q)}},\"limit\":${{limit}}}}")
}}

pub fn BrulionApi.log(_api: BrulionApi, msg: str) -> str needs {{ WasmBrulionHost }} {{
    host_call_json("log", "{{\"message\":${{json_quote(msg)}}}}")
}}
{write_helpers}
{defs_block}

fn scratch_eval() -> str needs {{ WasmBrulionHost }} {{
    let brulion = BrulionApi {{}}
    let _ = brulion
    {eval_body}
}}

@export("brulion_abi_version")
pub fn brulion_abi_version() -> i32 {{
    ABI_VERSION_V2
}}

@export("brulion_alloc")
pub fn brulion_alloc(len: i32) -> i32 {{
    provide {{ BloodRtAlloc }} {{
        if len <= 0i32 || len.to_u64() > MAX_IPC_BYTES {{
            return 0i32
        }}
        BloodRtAlloc.alloc(len, GUEST_ALLOC_ALIGN)
    }}
}}

@export("brulion_dealloc")
pub fn brulion_dealloc(ptr: i32, len: i32) {{
    provide {{ BloodRtAlloc }} {{
        if ptr <= 0i32 || len <= 0i32 {{
            return
        }}
        BloodRtAlloc.free(ptr, len)
    }}
}}

@export("brulion_manifest")
pub fn brulion_manifest() -> i64 {{
    provide {{ BloodRtAlloc, std.Unsafe }} {{
        leak_guest_str("{manifest_escaped}")
    }}
}}

@export("brulion_call")
pub fn brulion_call(req_ptr: i32, req_len: i32) -> i64 {{
    provide {{ BloodRtAlloc, WasmBrulionHost, std.Unsafe }} {{
        let _req = read_guest_utf8(req_ptr, req_len)
        let val = scratch_eval()
        let resp = "{{\"ok\":true,\"value\":${{json_quote(val)}}}}"
        leak_guest_str(resp)
    }}
}}

@export("brulion_dispose")
pub fn brulion_dispose() -> i32 {{
    0i32
}}
"#
    );

    (package_blood, scratch_blood, is_def)
}

/// Reads at most `cap` bytes from `reader`, draining any remainder so the child process cannot
/// block on a full OS pipe.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn read_bounded_stream<R: Read>(mut reader: R, cap: usize) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let mut truncated = false;
    let mut buf = [0u8; 4096];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() < cap {
                    let take = (cap - out.len()).min(n);
                    out.extend_from_slice(&buf[..take]);
                    if take < n {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
            Err(_) => break,
        }
    }
    (out, truncated)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) enum CompileOutcome {
    Ok(Vec<u8>),
    Timeout(String),
    Failed(String),
}

/// Invokes `blood build` via direct `Command::new` argv with a hard wall-clock timeout and
/// 256 KiB output cap, returning the raw compiled `.wasm` bytes on success.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) fn compile_blood_scratch_with_timeout(
    blood_bin: &Path,
    wasm_ld: &Path,
    src_dir: &Path,
    out_wasm: &Path,
    timeout: Duration,
) -> CompileOutcome {
    let mut child = match Command::new(blood_bin)
        .arg("build")
        .arg(src_dir)
        .args([
            "--target",
            "wasm32-unknown",
            "--emit",
            "cdylib",
            "--opt=1",
            "-o",
        ])
        .arg(out_wasm)
        .env("BLOOD_CPU", "-mno-simd128")
        .env("BLOOD_WASM_LD", wasm_ld)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return CompileOutcome::Failed(format!("Failed to launch blood compiler: {e}"));
        }
    };

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_handle = thread::spawn(move || {
        stdout_pipe
            .map(|p| read_bounded_stream(p, MAX_COMPILE_OUTPUT_BYTES))
            .unwrap_or_default()
    });
    let stderr_handle = thread::spawn(move || {
        stderr_pipe
            .map(|p| read_bounded_stream(p, MAX_COMPILE_OUTPUT_BYTES))
            .unwrap_or_default()
    });

    let started = Instant::now();
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return CompileOutcome::Failed(format!("Failed waiting for blood compiler: {e}"));
            }
        }
    };

    let Some(status) = exit_status else {
        // Do not block on `stdout_handle.join()` / `stderr_handle.join()` after a timeout:
        // an orphaned grandchild process (e.g. a linker child) may still hold the inherited pipe
        // FDs open briefly. Returning immediately guarantees the VM worker is never hung.
        return CompileOutcome::Timeout(format!(
            "Blood Scratch compilation timed out after {} s",
            timeout.as_secs()
        ));
    };

    let (stdout_bytes, stdout_trunc) = stdout_handle.join().unwrap_or_default();
    let (stderr_bytes, stderr_trunc) = stderr_handle.join().unwrap_or_default();

    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr_bytes);
        let stdout = String::from_utf8_lossy(&stdout_bytes);
        let mut msg = if !stderr.trim().is_empty() {
            stderr.trim().to_owned()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_owned()
        } else {
            format!("blood build exited with status {status}")
        };
        if stdout_trunc || stderr_trunc {
            msg.push_str("\n[compiler output truncated at 256 KiB]");
        }
        return CompileOutcome::Failed(msg);
    }

    let meta = match fs::symlink_metadata(out_wasm) {
        Ok(m) => m,
        Err(e) => {
            return CompileOutcome::Failed(format!(
                "blood build succeeded but output wasm was not found: {e}"
            ));
        }
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return CompileOutcome::Failed(
            "blood build output path is not a regular file (symlink refused)".to_owned(),
        );
    }
    if meta.len() as usize > MAX_WASM_BYTES {
        return CompileOutcome::Failed(format!(
            "Compiled scratch WASM exceeds maximum size of {} bytes",
            MAX_WASM_BYTES
        ));
    }
    match fs::read(out_wasm) {
        Ok(bytes) => CompileOutcome::Ok(bytes),
        Err(e) => CompileOutcome::Failed(format!("Failed reading compiled scratch WASM: {e}")),
    }
}

impl VmSession {
    /// Resets the Blood Scratch session definitions and removes its private cache directory.
    pub(super) fn reset_blood_scratch(&mut self) -> bool {
        self.blood_scratch.reset();
        true
    }

    /// Compiles and evaluates a Blood Scratch / REPL snippet inside a fresh `wasmi` sandbox.
    ///
    /// Security invariants:
    /// - Read-only by default (`allow_write == false` -> `permissions = []`).
    /// - When `allow_write == true`, grants `["write"]` ONLY (never `ai` or `app`).
    /// - Runs `relink_brulion_wasm_imports` zero-WASI gate before loading.
    /// - Enforces `64 MiB` linear memory, `SCRATCH_WASM_FUEL`, and `timeout_ms = 2000`.
    /// - Never appends failing snippets to `self.blood_scratch.definitions`.
    pub(super) fn eval_blood_scratch(
        &mut self,
        code: &str,
        _extension_id: Option<&str>,
        allow_write: bool,
        configured_blood_path: Option<&str>,
        cache_base: Option<&Path>,
    ) -> ExtConsoleResultDto {
        let started = Instant::now();
        let trimmed = code.trim();
        if trimmed.is_empty() {
            return ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: elapsed_ms_since(started),
                mutated_paths: Vec::new(),
                error: Some("Blood Scratch snippet is empty.".to_owned()),
                app_actions: Vec::new(),
            };
        }

        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let _ = (allow_write, configured_blood_path, cache_base);
            let msg =
                "Blood Scratch / REPL requires the desktop app with an external Blood toolchain."
                    .to_owned();
            self.console_log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push("error", &msg, "console");
            ExtConsoleResultDto {
                ok: false,
                status: BLOOD_TOOLCHAIN_UNAVAILABLE_CODE.to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: elapsed_ms_since(started),
                mutated_paths: Vec::new(),
                error: Some(msg),
                app_actions: Vec::new(),
            }
        }

        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let tc = match discover_blood_toolchain(configured_blood_path) {
                Ok(tc) => tc,
                Err(err) => {
                    let msg = err.message;
                    self.console_log
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push("error", &msg, "console");
                    return ExtConsoleResultDto {
                        ok: false,
                        status: BLOOD_TOOLCHAIN_UNAVAILABLE_CODE.to_owned(),
                        output: String::new(),
                        value: JsonValue::Null,
                        logs: Vec::new(),
                        elapsed_ms: elapsed_ms_since(started),
                        mutated_paths: Vec::new(),
                        error: Some(msg),
                        app_actions: Vec::new(),
                    };
                }
            };

            let fallback_base = PathBuf::from(&self.device_state);
            let effective_base = cache_base.unwrap_or(fallback_base.as_path());
            let session_dir = match self.blood_scratch.ensure_session_dir(effective_base) {
                Ok(dir) => dir,
                Err(err) => {
                    self.console_log
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push("error", &err, "console");
                    return ExtConsoleResultDto {
                        ok: false,
                        status: "error".to_owned(),
                        output: String::new(),
                        value: JsonValue::Null,
                        logs: Vec::new(),
                        elapsed_ms: elapsed_ms_since(started),
                        mutated_paths: Vec::new(),
                        error: Some(err),
                        app_actions: Vec::new(),
                    };
                }
            };

            self.blood_scratch.eval_seq = self.blood_scratch.eval_seq.saturating_add(1);
            let eval_dir = session_dir.join(format!("eval-{}", self.blood_scratch.eval_seq));
            if let Err(err) = ensure_private_dir(&eval_dir) {
                return ExtConsoleResultDto {
                    ok: false,
                    status: "error".to_owned(),
                    output: String::new(),
                    value: JsonValue::Null,
                    logs: Vec::new(),
                    elapsed_ms: elapsed_ms_since(started),
                    mutated_paths: Vec::new(),
                    error: Some(err),
                    app_actions: Vec::new(),
                };
            }

            let (pkg_text, src_text, is_def) =
                generate_scratch_package(&self.blood_scratch.definitions, trimmed, allow_write);
            if let Err(e) = fs::write(eval_dir.join("package.blood"), pkg_text)
                .and_then(|()| fs::write(eval_dir.join("scratch.blood"), src_text))
            {
                let _ = fs::remove_dir_all(&eval_dir);
                return ExtConsoleResultDto {
                    ok: false,
                    status: "error".to_owned(),
                    output: String::new(),
                    value: JsonValue::Null,
                    logs: Vec::new(),
                    elapsed_ms: elapsed_ms_since(started),
                    mutated_paths: Vec::new(),
                    error: Some(format!("Failed writing Blood Scratch sources: {e}")),
                    app_actions: Vec::new(),
                };
            }

            let out_wasm = eval_dir.join("scratch.raw.wasm");
            let compile_res = compile_blood_scratch_with_timeout(
                &tc.blood_bin,
                &tc.wasm_ld,
                &eval_dir,
                &out_wasm,
                SCRATCH_COMPILE_TIMEOUT,
            );
            let _ = fs::remove_dir_all(&eval_dir);

            let raw_wasm = match compile_res {
                CompileOutcome::Ok(bytes) => bytes,
                CompileOutcome::Timeout(msg) => {
                    self.console_log
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push("error", &msg, "console");
                    return ExtConsoleResultDto {
                        ok: false,
                        status: "timeout".to_owned(),
                        output: String::new(),
                        value: JsonValue::Null,
                        logs: Vec::new(),
                        elapsed_ms: elapsed_ms_since(started),
                        mutated_paths: Vec::new(),
                        error: Some(msg),
                        app_actions: Vec::new(),
                    };
                }
                CompileOutcome::Failed(msg) => {
                    self.console_log
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push("error", &msg, "console");
                    return ExtConsoleResultDto {
                        ok: false,
                        status: "error".to_owned(),
                        output: String::new(),
                        value: JsonValue::Null,
                        logs: Vec::new(),
                        elapsed_ms: elapsed_ms_since(started),
                        mutated_paths: Vec::new(),
                        error: Some(msg),
                        app_actions: Vec::new(),
                    };
                }
            };

            let res = self.execute_blood_scratch_wasm(
                &raw_wasm,
                allow_write,
                WasmLimits {
                    fuel: SCRATCH_WASM_FUEL,
                    memory_bytes: SCRATCH_WASM_MEMORY_BYTES,
                    table_elements: SCRATCH_WASM_TABLE_ELEMENTS,
                },
                started,
            );
            if res.ok && is_def {
                if self.blood_scratch.definitions.len() >= MAX_SCRATCH_DEFINITIONS {
                    self.blood_scratch.definitions.remove(0);
                }
                self.blood_scratch.definitions.push(trimmed.to_owned());
            }
            res
        }
    }

    /// Relinks `raw_wasm` through the zero-WASI gate and executes its `eval` command inside an
    /// isolated `WasmEngine` with strict memory/fuel/timeout/permission bounds.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(super) fn execute_blood_scratch_wasm(
        &mut self,
        raw_wasm: &[u8],
        allow_write: bool,
        limits: WasmLimits,
        started: Instant,
    ) -> ExtConsoleResultDto {
        let relinked = match relink_brulion_wasm_imports(raw_wasm) {
            Ok(bytes) => bytes,
            Err(err) => {
                let msg = format!("Blood Scratch zero-WASI relink failed: {err}");
                self.console_log
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push("error", &msg, "console");
                return ExtConsoleResultDto {
                    ok: false,
                    status: "error".to_owned(),
                    output: String::new(),
                    value: JsonValue::Null,
                    logs: Vec::new(),
                    elapsed_ms: elapsed_ms_since(started),
                    mutated_paths: Vec::new(),
                    error: Some(msg),
                    app_actions: Vec::new(),
                };
            }
        };

        // Read-only by default; `allow_write` grants ONLY `"write"`, NEVER `"ai"` or `"app"`.
        let permissions: Vec<String> = if allow_write {
            vec!["write".to_owned()]
        } else {
            Vec::new()
        };

        let capture = Rc::new(RefCell::new(CallCapture::default()));
        let mut host_raw = NotebookHost::new(
            Rc::clone(&self.vault),
            Rc::clone(&self.index),
            HostOptions {
                language: self.locale.clone(),
                ui_language: self.locale.clone(),
                update_index: true,
                max_blocks: 20_000,
                dry_run: false,
                ..HostOptions::default()
            },
        );
        {
            let cap = Rc::clone(&capture);
            let ring = Arc::clone(&self.console_log);
            host_raw.on_log = Some(Box::new(move |_ext, msg| {
                cap.borrow_mut().push_log(CONSOLE_EXT_ID, msg);
                ring.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push("print", msg, "console");
            }));
        }
        {
            let cap = Rc::clone(&capture);
            host_raw.on_written = Some(Box::new(move |_ext, path| {
                cap.borrow_mut().push_mutated(path);
            }));
        }

        let host: Rc<RefCell<dyn brulion_extensions::Host>> = Rc::new(RefCell::new(host_raw));
        let engine = WasmEngine::new();
        if let Err(err) = engine.start(host, limits) {
            return ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: elapsed_ms_since(started),
                mutated_paths: Vec::new(),
                error: Some(err),
                app_actions: Vec::new(),
            };
        }

        let plugin = WasmPlugin::new(SCRATCH_PLUGIN_ID, relinked)
            .named("Blood Scratch")
            .permissions(permissions)
            .ephemeral(true);
        let exec_started = Instant::now();
        let loaded = engine.load(&plugin);
        if !loaded.ok() {
            let status = if loaded.status == Status::Timeout {
                "timeout"
            } else {
                "error"
            };
            let msg = if loaded.error.is_empty() {
                format!(
                    "Blood Scratch module failed to load ({})",
                    loaded.status.name()
                )
            } else {
                loaded.error
            };
            self.console_log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push("error", &msg, "console");
            return ExtConsoleResultDto {
                ok: false,
                status: status.to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: capture.borrow().logs.clone(),
                elapsed_ms: elapsed_ms_since(started),
                mutated_paths: capture.borrow().mutated_paths.clone(),
                error: Some(msg),
                app_actions: Vec::new(),
            };
        }

        let call_res = engine.run_command(SCRATCH_PLUGIN_ID, "eval", &VariantMap::new());
        let exec_elapsed_ms = elapsed_ms_since(exec_started);
        let logs = capture.borrow().logs.clone();
        let mutated_paths = capture.borrow().mutated_paths.clone();

        if call_res.status == Status::Timeout || exec_elapsed_ms > SCRATCH_EXEC_TIMEOUT_MS {
            let msg = format!(
                "Blood Scratch evaluation exceeded {} ms execution limit",
                SCRATCH_EXEC_TIMEOUT_MS
            );
            self.console_log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push("error", &msg, "console");
            return ExtConsoleResultDto {
                ok: false,
                status: "timeout".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs,
                elapsed_ms: elapsed_ms_since(started),
                mutated_paths,
                error: Some(msg),
                app_actions: Vec::new(),
            };
        }

        if !call_res.ok() {
            let msg = if call_res.error.is_empty() {
                format!(
                    "Blood Scratch evaluation failed ({})",
                    call_res.status.name()
                )
            } else {
                call_res.error
            };
            self.console_log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push("error", &msg, "console");
            return ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs,
                elapsed_ms: elapsed_ms_since(started),
                mutated_paths,
                error: Some(msg),
                app_actions: Vec::new(),
            };
        }

        let json_val = variant_to_serde_json(&call_res.value);
        let output = match &json_val {
            JsonValue::String(s) => s.clone(),
            JsonValue::Null => String::new(),
            other => serde_json::to_string_pretty(other).unwrap_or_default(),
        };
        if !output.is_empty() {
            self.console_log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push("result", &output, "console");
        }

        ExtConsoleResultDto {
            ok: true,
            status: "ok".to_owned(),
            output,
            value: json_val,
            logs,
            elapsed_ms: elapsed_ms_since(started),
            mutated_paths,
            error: None,
            app_actions: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_scratch_package_uses_valid_blood_v0_0_28_syntax() {
        let (_pkg_ro, src_ro, is_def_ro) = generate_scratch_package(&[], "brulion.today()", false);
        assert!(!is_def_ro);
        assert!(src_ro.contains("@derive(Copy)\npub struct BrulionApi {}"));
        assert!(src_ro.contains("pub fn BrulionApi.today(_api: BrulionApi)"));
        assert!(src_ro.contains("pub fn BrulionApi.search(_api: BrulionApi, q: str, limit: i32)"));
        assert!(src_ro.contains("${json_quote(q)}"));
        assert!(src_ro.contains("${limit}"));
        assert!(src_ro.contains("${json_quote(val)}"));
        assert!(!src_ro.contains("impl BrulionApi"));
        assert!(!src_ro.contains(".to_string()"));
        assert!(!src_ro.contains("\" + json_quote"));
        assert!(!src_ro.contains("pub fn BrulionApi.write("));

        let (_pkg_rw, src_rw, is_def_rw) =
            generate_scratch_package(&[], "pub fn helper() -> str { \"ok\" }", true);
        assert!(is_def_rw);
        assert!(
            src_rw.contains("pub fn BrulionApi.write(_api: BrulionApi, page: str, content: str)")
        );
        assert!(src_rw.contains(
            "pub fn BrulionApi.append_journal(_api: BrulionApi, date: str, markdown: str)"
        ));
        assert!(src_rw.contains("${json_quote(page)}"));
        assert!(src_rw.contains("${json_quote(content)}"));
        assert!(!src_rw.contains("impl BrulionApi"));
        assert!(!src_rw.contains(".to_string()"));
        assert!(!src_rw.contains("\" + json_quote"));
    }

    #[cfg(unix)]
    #[test]
    fn private_dir_enforces_0700_refuses_symlinks_and_cleans_on_drop_and_reset() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("real-target");
        fs::create_dir_all(&target).unwrap();
        let symlink_path = tmp.path().join("blood-scratch");
        std::os::unix::fs::symlink(&target, &symlink_path).unwrap();

        let err = ensure_private_dir(&symlink_path).unwrap_err();
        assert!(err.contains("symlink"), "unexpected err: {err}");

        let clean_base = tempfile::tempdir().unwrap();
        let created_dir = {
            let mut scratch = BloodScratchSession::default();
            let dir = scratch.ensure_session_dir(clean_base.path()).unwrap();
            let mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "scratch session dir must be 0o700");
            let parent_mode = fs::metadata(clean_base.path().join("blood-scratch"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(parent_mode, 0o700, "blood-scratch parent dir must be 0o700");
            scratch.definitions.push("fn helper() -> i32 { 42 }".into());
            scratch.reset();
            assert!(scratch.definitions.is_empty());
            assert!(!dir.exists(), "reset() must remove scratch session dir");

            // Recreate and verify Drop removes it too.
            let dir2 = scratch.ensure_session_dir(clean_base.path()).unwrap();
            assert!(dir2.exists());
            dir2
        };
        assert!(
            !created_dir.exists(),
            "Drop must remove scratch session dir"
        );
    }

    #[cfg(unix)]
    #[test]
    fn compile_timeout_kills_hanging_compiler_and_caps_stderr() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = tempfile::tempdir().unwrap();
        let src_dir = tmp.path().join("src");
        fs::create_dir_all(&src_dir).unwrap();
        let out_wasm = tmp.path().join("out.wasm");

        // 1. Hanging compiler -> CompileOutcome::Timeout within bounded duration.
        let slow_bin = tmp.path().join("slow-blood");
        fs::write(&slow_bin, "#!/bin/sh\nsleep 30\n").unwrap();
        fs::set_permissions(&slow_bin, fs::Permissions::from_mode(0o755)).unwrap();

        let started = Instant::now();
        let res = compile_blood_scratch_with_timeout(
            &slow_bin,
            &slow_bin,
            &src_dir,
            &out_wasm,
            Duration::from_millis(200),
        );
        assert!(matches!(res, CompileOutcome::Timeout(_)));
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "timed-out compiler must be killed promptly"
        );

        // 2. Noisy failing compiler -> stderr capped at 256 KiB.
        let noisy_bin = tmp.path().join("noisy-blood");
        fs::write(
            &noisy_bin,
            "#!/bin/sh\ndd if=/dev/zero bs=1024 count=400 2>/dev/null | tr '\\0' 'X' >&2\nexit 1\n",
        )
        .unwrap();
        fs::set_permissions(&noisy_bin, fs::Permissions::from_mode(0o755)).unwrap();
        match compile_blood_scratch_with_timeout(
            &noisy_bin,
            &noisy_bin,
            &src_dir,
            &out_wasm,
            Duration::from_secs(5),
        ) {
            CompileOutcome::Failed(msg) => {
                assert!(
                    msg.contains("truncated at 256 KiB"),
                    "expected truncation notice, len={}",
                    msg.len()
                );
                assert!(msg.len() <= MAX_COMPILE_OUTPUT_BYTES + 256);
            }
            CompileOutcome::Ok(_) | CompileOutcome::Timeout(_) => {
                panic!("expected CompileOutcome::Failed")
            }
        }
    }

    #[test]
    fn scratch_wasm_executor_enforces_zero_wasi_readonly_default_and_timeout() {
        let tmp = tempfile::tempdir().unwrap();
        let mut session = VmSession::open(&tmp.path().to_string_lossy(), "en").unwrap();

        // 1. WASI-importing WASM rejected by relinker gate.
        let mut wasi_wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        // Type section: 1 fn () -> ()
        wasi_wasm.extend_from_slice(&[1, 4, 1, 0x60, 0, 0]);
        // Import section: wasi_snapshot_preview1.fd_write
        let mut imp = vec![1];
        let m = b"wasi_snapshot_preview1";
        imp.push(m.len() as u8);
        imp.extend_from_slice(m);
        let f = b"fd_write";
        imp.push(f.len() as u8);
        imp.extend_from_slice(f);
        imp.extend_from_slice(&[0x00, 0x00]);
        wasi_wasm.push(2);
        wasi_wasm.push(imp.len() as u8);
        wasi_wasm.extend_from_slice(&imp);

        let res = session.execute_blood_scratch_wasm(
            &wasi_wasm,
            false,
            WasmLimits::default(),
            Instant::now(),
        );
        assert!(!res.ok);
        assert!(
            res.error.as_deref().unwrap_or("").contains("zero-WASI"),
            "expected zero-WASI rejection: {res:?}"
        );

        // 2. Infinite loop in brulion_call traps to `status: "timeout"` via fuel budget.
        let manifest = br#"{"abiVersion":2,"id":"blood-scratch","name":"Scratch","commands":[{"name":"eval","label":"Eval"}]}"#;
        let ret = br#"{"ok":true,"value":"ok"}"#;
        let mut data_buf = Vec::new();
        data_buf.extend_from_slice(manifest);
        data_buf.extend_from_slice(ret);
        let pack = |p: u32, l: u32| (((p as u64) << 32) | (l as u64)) as i64;

        fn uleb(out: &mut Vec<u8>, mut v: u32) {
            loop {
                let mut b = (v & 0x7f) as u8;
                v >>= 7;
                if v != 0 {
                    b |= 0x80;
                }
                out.push(b);
                if v == 0 {
                    break;
                }
            }
        }
        fn sleb32(out: &mut Vec<u8>, mut v: i32) {
            loop {
                let mut b = (v & 0x7f) as u8;
                v >>= 7;
                let done = (v == 0 && (b & 0x40) == 0) || (v == -1 && (b & 0x40) != 0);
                if !done {
                    b |= 0x80;
                }
                out.push(b);
                if done {
                    break;
                }
            }
        }
        fn sleb64(out: &mut Vec<u8>, mut v: i64) {
            loop {
                let mut b = (v & 0x7f) as u8;
                v >>= 7;
                let done = (v == 0 && (b & 0x40) == 0) || (v == -1 && (b & 0x40) != 0);
                if !done {
                    b |= 0x80;
                }
                out.push(b);
                if done {
                    break;
                }
            }
        }
        fn sec(out: &mut Vec<u8>, id: u8, p: &[u8]) {
            out.push(id);
            uleb(out, p.len() as u32);
            out.extend_from_slice(p);
        }

        let mut loop_wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        let mut types = Vec::new();
        uleb(&mut types, 5);
        types.extend_from_slice(&[0x60, 0, 1, 0x7f]);
        types.extend_from_slice(&[0x60, 0, 1, 0x7e]);
        types.extend_from_slice(&[0x60, 1, 0x7f, 1, 0x7f]);
        types.extend_from_slice(&[0x60, 2, 0x7f, 0x7f, 0]);
        types.extend_from_slice(&[0x60, 2, 0x7f, 0x7f, 1, 0x7e]);
        sec(&mut loop_wasm, 1, &types);
        sec(&mut loop_wasm, 3, &[5, 0, 1, 2, 3, 4]);
        sec(&mut loop_wasm, 5, &[1, 0, 4]);
        let mut exps = Vec::new();
        uleb(&mut exps, 6);
        uleb(&mut exps, 6);
        exps.extend_from_slice(b"memory");
        exps.extend_from_slice(&[0x02, 0]);
        for (name, idx) in [
            ("brulion_abi_version", 0u32),
            ("brulion_manifest", 1),
            ("brulion_alloc", 2),
            ("brulion_dealloc", 3),
            ("brulion_call", 4),
        ] {
            uleb(&mut exps, name.len() as u32);
            exps.extend_from_slice(name.as_bytes());
            exps.push(0x00);
            uleb(&mut exps, idx);
        }
        sec(&mut loop_wasm, 7, &exps);
        let mut b0 = vec![0, 0x41];
        sleb32(&mut b0, 2);
        b0.push(0x0b);
        let mut b1 = vec![0, 0x42];
        sleb64(&mut b1, pack(256, manifest.len() as u32));
        b1.push(0x0b);
        let mut b2 = vec![0, 0x41];
        sleb32(&mut b2, 2048);
        b2.push(0x0b);
        let b3 = vec![0, 0x0b];
        // Infinite loop in brulion_call: loop (br 0) end i64.const 0 end
        let b4 = vec![0, 0x03, 0x40, 0x0c, 0x00, 0x0b, 0x42, 0x00, 0x0b];
        let mut code = Vec::new();
        uleb(&mut code, 5);
        for body in [b0, b1, b2, b3, b4] {
            uleb(&mut code, body.len() as u32);
            code.extend_from_slice(&body);
        }
        sec(&mut loop_wasm, 10, &code);
        let mut data = vec![1, 0, 0x41];
        sleb32(&mut data, 256);
        data.push(0x0b);
        uleb(&mut data, data_buf.len() as u32);
        data.extend_from_slice(&data_buf);
        sec(&mut loop_wasm, 11, &data);

        let timeout_res = session.execute_blood_scratch_wasm(
            &loop_wasm,
            false,
            WasmLimits {
                fuel: 50_000,
                memory_bytes: SCRATCH_WASM_MEMORY_BYTES,
                table_elements: SCRATCH_WASM_TABLE_ELEMENTS,
            },
            Instant::now(),
        );
        assert!(!timeout_res.ok);
        assert_eq!(timeout_res.status, "timeout");
        assert!(
            session.blood_scratch.definitions.is_empty(),
            "failed/timed-out scratch snippet must never append to session definitions"
        );

        // 3. Read-only default (`allow_write: false`) refuses a manifest declaring `write` cap;
        //    `allow_write: true` allows `write` while still refusing `ai` / `app`!
        let mut write_wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        let write_manifest = br#"{"abiVersion":2,"id":"blood-scratch","name":"Scratch","declaredCaps":["write"],"commands":[{"name":"eval","label":"Eval"}]}"#;
        let mut wdata_buf = Vec::new();
        wdata_buf.extend_from_slice(write_manifest);
        wdata_buf.extend_from_slice(ret);
        sec(&mut write_wasm, 1, &types);
        sec(&mut write_wasm, 3, &[5, 0, 1, 2, 3, 4]);
        sec(&mut write_wasm, 5, &[1, 0, 4]);
        sec(&mut write_wasm, 7, &exps);
        let mut wb0 = vec![0, 0x41];
        sleb32(&mut wb0, 2);
        wb0.push(0x0b);
        let mut wb1 = vec![0, 0x42];
        sleb64(&mut wb1, pack(256, write_manifest.len() as u32));
        wb1.push(0x0b);
        let mut wb2 = vec![0, 0x41];
        sleb32(&mut wb2, 2048);
        wb2.push(0x0b);
        let wb3 = vec![0, 0x0b];
        let mut wb4 = vec![0, 0x42];
        sleb64(
            &mut wb4,
            pack(256 + write_manifest.len() as u32, ret.len() as u32),
        );
        wb4.push(0x0b);
        let mut wcode = Vec::new();
        uleb(&mut wcode, 5);
        for body in [wb0, wb1, wb2, wb3, wb4] {
            uleb(&mut wcode, body.len() as u32);
            wcode.extend_from_slice(&body);
        }
        sec(&mut write_wasm, 10, &wcode);
        let mut wdata = vec![1, 0, 0x41];
        sleb32(&mut wdata, 256);
        wdata.push(0x0b);
        uleb(&mut wdata, wdata_buf.len() as u32);
        wdata.extend_from_slice(&wdata_buf);
        sec(&mut write_wasm, 11, &wdata);

        let ro_denied = session.execute_blood_scratch_wasm(
            &write_wasm,
            false,
            WasmLimits::default(),
            Instant::now(),
        );
        assert!(
            !ro_denied.ok,
            "allow_write=false must block write capability: {ro_denied:?}"
        );
        let rw_ok = session.execute_blood_scratch_wasm(
            &write_wasm,
            true,
            WasmLimits::default(),
            Instant::now(),
        );
        assert!(rw_ok.ok, "allow_write=true must allow write cap: {rw_ok:?}");

        // `allow_write=true` must STILL refuse `app` / `ai` capabilities.
        let mut app_wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        let app_manifest = br#"{"abiVersion":2,"id":"blood-scratch","name":"Scratch","declaredCaps":["app"],"commands":[{"name":"eval","label":"Eval"}]}"#;
        let mut adata_buf = Vec::new();
        adata_buf.extend_from_slice(app_manifest);
        adata_buf.extend_from_slice(ret);
        sec(&mut app_wasm, 1, &types);
        sec(&mut app_wasm, 3, &[5, 0, 1, 2, 3, 4]);
        sec(&mut app_wasm, 5, &[1, 0, 4]);
        sec(&mut app_wasm, 7, &exps);
        let mut ab0 = vec![0, 0x41];
        sleb32(&mut ab0, 2);
        ab0.push(0x0b);
        let mut ab1 = vec![0, 0x42];
        sleb64(&mut ab1, pack(256, app_manifest.len() as u32));
        ab1.push(0x0b);
        let mut ab2 = vec![0, 0x41];
        sleb32(&mut ab2, 2048);
        ab2.push(0x0b);
        let ab3 = vec![0, 0x0b];
        let mut ab4 = vec![0, 0x42];
        sleb64(
            &mut ab4,
            pack(256 + app_manifest.len() as u32, ret.len() as u32),
        );
        ab4.push(0x0b);
        let mut acode = Vec::new();
        uleb(&mut acode, 5);
        for body in [ab0, ab1, ab2, ab3, ab4] {
            uleb(&mut acode, body.len() as u32);
            acode.extend_from_slice(&body);
        }
        sec(&mut app_wasm, 10, &acode);
        let mut adata = vec![1, 0, 0x41];
        sleb32(&mut adata, 256);
        adata.push(0x0b);
        uleb(&mut adata, adata_buf.len() as u32);
        adata.extend_from_slice(&adata_buf);
        sec(&mut app_wasm, 11, &adata);

        let app_denied = session.execute_blood_scratch_wasm(
            &app_wasm,
            true,
            WasmLimits::default(),
            Instant::now(),
        );
        assert!(
            !app_denied.ok,
            "allow_write=true must NEVER grant app/ai capabilities: {app_denied:?}"
        );
    }
}
