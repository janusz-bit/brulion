//! End-to-end C-ABI integration tests for `brulion_session_host_effect`.

use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_crypto::encode_base64;
use brulion_platform_ffi::{
    BRULION_PLATFORM_LINUX, BRULION_STATUS_INVALID_ARGUMENT, BRULION_STATUS_INVALID_UTF8,
    BRULION_STATUS_OK, BRULION_STATUS_RPC_ERROR, BrulionBytes, BrulionSession, BrulionStatus,
    brulion_bytes_free, brulion_session_free, brulion_session_host_effect,
    brulion_session_new_memory, brulion_session_rpc_call,
};
use image::codecs::jpeg::JpegEncoder;
use image::{Rgb, RgbImage};
use serde_json::{Value, json};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_temp_dir(label: &str) -> PathBuf {
    let n = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "brulion-ffi-exec-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[allow(unsafe_code)]
fn take_bytes_as_string(bytes: BrulionBytes) -> String {
    let text = if bytes.ptr.is_null() || bytes.len == 0 {
        String::new()
    } else {
        // SAFETY: `bytes` was returned by `brulion-platform-ffi` and is un-freed.
        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        std::str::from_utf8(slice)
            .expect("FFI returned valid UTF-8")
            .to_owned()
    };
    // SAFETY: `bytes` is uniquely owned and freed exactly once here.
    unsafe { brulion_bytes_free(bytes) };
    text
}

struct SessionGuard(*mut BrulionSession);

impl SessionGuard {
    #[allow(unsafe_code)]
    fn new_memory() -> Self {
        let mut session: *mut BrulionSession = ptr::null_mut();
        // SAFETY: valid writable local out-pointer.
        let status = unsafe { brulion_session_new_memory(BRULION_PLATFORM_LINUX, &mut session) };
        assert_eq!(status, BRULION_STATUS_OK);
        assert!(!session.is_null());
        Self(session)
    }

    #[allow(unsafe_code)]
    fn rpc(&self, method: &str, params: Value) -> (BrulionStatus, Value) {
        let params_str = params.to_string();
        let mut out = BrulionBytes::empty();
        // SAFETY: session handle is live and slices/out pointer are valid for the call.
        let status = unsafe {
            brulion_session_rpc_call(
                self.0,
                method.as_ptr(),
                method.len(),
                params_str.as_ptr(),
                params_str.len(),
                &mut out,
            )
        };
        let text = take_bytes_as_string(out);
        let val = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).expect("valid JSON response")
        };
        (status, val)
    }

    #[allow(unsafe_code)]
    fn host_effect(&self, effect_kind: &str, payload: Value) -> (BrulionStatus, Value) {
        let payload_str = payload.to_string();
        let mut out = BrulionBytes::empty();
        // SAFETY: session handle is live and slices/out pointer are valid for the call.
        let status = unsafe {
            brulion_session_host_effect(
                self.0,
                effect_kind.as_ptr(),
                effect_kind.len(),
                payload_str.as_ptr(),
                payload_str.len(),
                &mut out,
            )
        };
        let text = take_bytes_as_string(out);
        let val = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).expect("valid JSON response")
        };
        (status, val)
    }
}

impl Drop for SessionGuard {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: `self.0` is uniquely owned and released exactly once.
        unsafe { brulion_session_free(self.0) };
    }
}

fn synthetic_document_jpeg(width: u32, height: u32) -> Vec<u8> {
    let mut img = RgbImage::from_pixel(width, height, Rgb([28, 30, 34]));
    // Draw a bright white sheet centered on a dark desk background for corner detection.
    let mx = width / 6;
    let my = height / 6;
    for y in my..(height - my) {
        for x in mx..(width - mx) {
            img.put_pixel(x, y, Rgb([246, 245, 240]));
        }
    }
    // Add dark "ink" horizontal stripes so look filtering exercises real contrast.
    for row in (my + 20..(height - my - 20)).step_by(18) {
        for x in (mx + 20)..(width - mx - 20) {
            img.put_pixel(x, row, Rgb([20, 20, 24]));
            if row + 1 < height - my {
                img.put_pixel(x, row + 1, Rgb([30, 30, 36]));
            }
        }
    }
    let mut jpeg = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(Cursor::new(&mut jpeg), 90);
    encoder.encode_image(&img).expect("encode synthetic JPEG");
    jpeg
}

fn build_pdf_with_polish_outline() -> Vec<u8> {
    // UTF-16BE with BOM for "Rozdział 1: Żółw"
    let title_units: Vec<u16> = "Rozdział 1: Żółw".encode_utf16().collect();
    let mut title_hex = String::from("FEFF");
    for u in title_units {
        title_hex.push_str(&format!("{u:04X}"));
    }

    let objects = vec![
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R >>\nendobj\n".to_owned(),
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_owned(),
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj\n".to_owned(),
        "4 0 obj\n<< /Type /Outlines /First 5 0 R /Last 5 0 R /Count 1 >>\nendobj\n".to_owned(),
        format!(
            "5 0 obj\n<< /Title <{title_hex}> /Parent 4 0 R /Dest [3 0 R /XYZ 0 792 0] >>\nendobj\n"
        ),
    ];

    let mut pdf = Vec::from(b"%PDF-1.4\n".as_slice());
    let mut offsets = vec![0usize];
    for obj in &objects {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj.as_bytes());
    }
    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for off in &offsets[1..] {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

#[test]
#[allow(unsafe_code)]
fn ffi_guards_reject_null_and_invalid_utf8_inputs() {
    let session = SessionGuard::new_memory();
    let mut out = BrulionBytes::empty();

    // SAFETY: exercising explicit NULL and invalid-UTF-8 rejection paths.
    unsafe {
        assert_eq!(
            brulion_session_host_effect(
                ptr::null_mut(),
                b"host_pty_required".as_ptr(),
                17,
                ptr::null(),
                0,
                &mut out,
            ),
            BRULION_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            brulion_session_host_effect(
                session.0,
                b"host_pty_required".as_ptr(),
                17,
                ptr::null(),
                0,
                ptr::null_mut(),
            ),
            BRULION_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            brulion_session_host_effect(session.0, ptr::null(), 0, ptr::null(), 0, &mut out),
            BRULION_STATUS_INVALID_ARGUMENT
        );
        let bad_utf8 = [0xffu8, 0xfeu8];
        assert_eq!(
            brulion_session_host_effect(
                session.0,
                bad_utf8.as_ptr(),
                bad_utf8.len(),
                ptr::null(),
                0,
                &mut out,
            ),
            BRULION_STATUS_INVALID_UTF8
        );
        brulion_bytes_free(out);
    }

    // NULL payload with len == 0 must be accepted as `{}`.
    let mut out2 = BrulionBytes::empty();
    // SAFETY: valid session handle and writable out buffer.
    let status = unsafe {
        brulion_session_host_effect(
            session.0,
            b"host_pty_required".as_ptr(),
            17,
            ptr::null(),
            0,
            &mut out2,
        )
    };
    assert_eq!(status, BRULION_STATUS_RPC_ERROR);
    let err: Value = serde_json::from_str(&take_bytes_as_string(out2)).unwrap();
    assert_eq!(err["code"], json!("host_pty_required"));
}

#[test]
fn sandbox_vm_executes_luau_and_wasmi_builtin_plugins() {
    let session = SessionGuard::new_memory();

    // 1. Luau eval with arithmetic + Polish UTF-8 string
    let (status, val) = session.host_effect(
        "host_sandbox_vm_required",
        json!({
            "op": "luau_eval",
            "code": r#"return { sum = 20 + 22, greeting = "zażółć gęślą jaźń" }"#,
            "name": "test-luau"
        }),
    );
    assert_eq!(status, BRULION_STATUS_OK, "val={val}");
    assert_eq!(val["engine"], json!("luau"));
    assert_eq!(val["value"]["sum"], json!(42));
    assert_eq!(val["value"]["greeting"], json!("zażółć gęślą jaźń"));

    // 2. Luau syntax/runtime errors fail explicitly
    let (err_status, err_val) = session.host_effect(
        "host_sandbox_vm_required",
        json!({"op": "luau_eval", "code": "error('boom')"}),
    );
    assert_eq!(err_status, BRULION_STATUS_RPC_ERROR);
    assert_eq!(err_val["code"], json!("sandbox_error"));

    // 3. List all 4 built-in WASM plugins
    let (list_status, list_val) =
        session.host_effect("host_sandbox_vm_required", json!({"op": "wasm_list"}));
    assert_eq!(list_status, BRULION_STATUS_OK, "list={list_val}");
    assert_eq!(list_val["engine"], json!("wasmi"));
    assert_eq!(list_val["count"], json!(4));
    let ids: Vec<&str> = list_val["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["id"].as_str())
        .collect();
    assert!(ids.contains(&"silownia"));
    assert!(ids.contains(&"asystent"));
    assert!(ids.contains(&"nawyki"));
    assert!(ids.contains(&"fiszki"));

    // 4. Inspect all 4 built-in plugins inside wasmi
    for id in ["silownia", "asystent", "nawyki", "fiszki"] {
        let (insp_status, insp_val) = session.host_effect(
            "host_sandbox_vm_required",
            json!({"op": "wasm_inspect", "pluginId": id, "language": "pl"}),
        );
        assert_eq!(insp_status, BRULION_STATUS_OK, "id={id} insp={insp_val}");
        assert_eq!(insp_val["pluginId"], json!(id));
        assert!(
            insp_val["commands"]
                .as_array()
                .is_some_and(|cmds| !cmds.is_empty())
                || insp_val["views"]
                    .as_array()
                    .is_some_and(|views| !views.is_empty()),
            "expected `{id}` to expose at least one command or view: {insp_val}"
        );
    }

    // 5. Execute a real view render on built-in `nawyki` inside wasmi
    let (_, nawyki_insp) = session.host_effect(
        "host_sandbox_vm_required",
        json!({"op": "wasm_inspect", "pluginId": "nawyki", "language": "pl"}),
    );
    let view_name = nawyki_insp["views"][0]["name"]
        .as_str()
        .expect("nawyki exposes a view");
    let (render_st, render_val) = session.host_effect(
        "host_sandbox_vm_required",
        json!({
            "op": "wasm_render_view",
            "pluginId": "nawyki",
            "view": view_name,
            "language": "pl",
            "params": {}
        }),
    );
    assert_eq!(render_st, BRULION_STATUS_OK, "render={render_val}");
    assert_eq!(render_val["engine"], json!("wasmi"));
    assert_eq!(render_val["ok"], json!(true));
    assert_eq!(render_val["pluginId"], json!("nawyki"));
    assert!(render_val["value"].is_object() || render_val["value"].is_array());
}

#[test]
fn pdf_and_image_codecs_execute_docscan_pdfoutline_and_image_inspection() {
    let session = SessionGuard::new_memory();

    // 1. PDF outline extraction with Polish UTF-16BE title
    let pdf_bytes = build_pdf_with_polish_outline();
    let (status, outline) = session.host_effect(
        "host_pdf_codec_required",
        json!({
            "op": "pdf_outline",
            "pdfBase64": encode_base64(&pdf_bytes),
        }),
    );
    assert_eq!(status, BRULION_STATUS_OK, "outline={outline}");
    assert_eq!(outline["count"], json!(1));
    assert_eq!(outline["entries"][0]["title"], json!("Rozdział 1: Żółw"));
    assert_eq!(outline["entries"][0]["page"], json!(1));

    // Reject non-PDF bytes
    let (bad_status, bad_val) = session.host_effect(
        "host_pdf_codec_required",
        json!({
            "op": "pdf_outline",
            "pdfBase64": encode_base64(b"not a pdf"),
        }),
    );
    assert_eq!(bad_status, BRULION_STATUS_RPC_ERROR);
    assert_eq!(bad_val["code"], json!("invalid_pdf"));

    // Honest error for pdf_render_page
    let (render_status, render_val) = session.host_effect(
        "host_pdf_codec_required",
        json!({"op": "pdf_render_page", "pdfBase64": encode_base64(&pdf_bytes)}),
    );
    assert_eq!(render_status, BRULION_STATUS_RPC_ERROR);
    assert_eq!(render_val["code"], json!("host_pdf_renderer_unavailable"));

    // 2. Image inspection (JPEG + PNG IHDR)
    let jpeg = synthetic_document_jpeg(240, 320);
    let jpeg_b64 = encode_base64(&jpeg);
    let (img_status, img_val) = session.host_effect(
        "host_image_codec_required",
        json!({"op": "inspect_image", "imageBase64": jpeg_b64}),
    );
    assert_eq!(img_status, BRULION_STATUS_OK, "img={img_val}");
    assert_eq!(img_val["format"], json!("jpeg"));
    assert_eq!(img_val["width"], json!(240));
    assert_eq!(img_val["height"], json!(320));

    let mut png = Vec::from(b"\x89PNG\r\n\x1a\n".as_slice());
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&64u32.to_be_bytes());
    png.extend_from_slice(&48u32.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0]);
    let (png_status, png_val) = session.host_effect(
        "host_image_codec_required",
        json!({"op": "inspect_image", "imageBase64": encode_base64(&png)}),
    );
    assert_eq!(png_status, BRULION_STATUS_OK, "png={png_val}");
    assert_eq!(png_val["format"], json!("png"));
    assert_eq!(png_val["width"], json!(64));
    assert_eq!(png_val["height"], json!(48));

    // 3. Docscan corner detection + page processing + raster-to-PDF
    let (det_status, det_val) = session.host_effect(
        "host_image_codec_required",
        json!({"op": "docscan_detect_corners", "imageBase64": jpeg_b64}),
    );
    assert_eq!(det_status, BRULION_STATUS_OK, "det={det_val}");
    assert_eq!(det_val["detected"], json!(true));
    let corners = det_val["corners"].clone();
    assert_eq!(corners.as_array().unwrap().len(), 4);

    let (proc_status, proc_val) = session.host_effect(
        "host_image_codec_required",
        json!({
            "op": "docscan_process_page",
            "imageBase64": jpeg_b64,
            "corners": corners,
            "look": "blackwhite",
            "maxSide": 400
        }),
    );
    assert_eq!(proc_status, BRULION_STATUS_OK, "proc={proc_val}");
    assert_eq!(proc_val["look"], json!("blackwhite"));
    let processed_jpeg_b64 = proc_val["jpegBase64"].as_str().unwrap();

    let (pdf_status, pdf_val) = session.host_effect(
        "host_pdf_codec_required",
        json!({
            "op": "docscan_to_pdf",
            "pagesJpegBase64": [processed_jpeg_b64],
        }),
    );
    assert_eq!(pdf_status, BRULION_STATUS_OK, "pdf={pdf_val}");
    assert_eq!(pdf_val["pageCount"], json!(1));
    assert!(pdf_val["byteLen"].as_u64().unwrap() > 100);
}

#[test]
fn tls_executor_rejects_ssrf_and_plaintext_and_masks_webhooks() {
    let session = SessionGuard::new_memory();

    let (st, val) = session.host_effect(
        "host_tls_required",
        json!({"op": "validate_url", "url": "https://example.com/api"}),
    );
    assert_eq!(st, BRULION_STATUS_OK, "val={val}");
    assert_eq!(val["ssrfSafe"], json!(true));

    let (st_http, val_http) = session.host_effect(
        "host_tls_required",
        json!({"op": "validate_url", "url": "http://example.com/api"}),
    );
    assert_eq!(st_http, BRULION_STATUS_RPC_ERROR);
    assert_eq!(val_http["code"], json!("plaintext_http_rejected"));

    for bad_url in [
        "https://127.0.0.1/internal",
        "https://10.20.30.40/admin",
        "https://192.168.0.1/router",
        "https://169.254.169.254/latest/meta-data/",
        "https://localhost/secret",
        "https://[::1]/secret",
    ] {
        let (st_b, val_b) = session.host_effect(
            "host_tls_required",
            json!({"op": "validate_url", "url": bad_url}),
        );
        assert_eq!(st_b, BRULION_STATUS_RPC_ERROR);
        assert_eq!(val_b["code"], json!("ssrf_blocked"), "url={bad_url}");
    }

    // Request against loopback MUST fail SSRF before opening any socket.
    let (req_st, req_val) = session.host_effect(
        "host_tls_required",
        json!({"op": "request", "url": "https://127.0.0.1:9/boom"}),
    );
    assert_eq!(req_st, BRULION_STATUS_RPC_ERROR);
    assert_eq!(req_val["code"], json!("ssrf_blocked"));

    // Webhook helpers from brulion-webhook.
    let (tok_st, tok_val) =
        session.host_effect("host_tls_required", json!({"op": "webhook_new_token"}));
    assert_eq!(tok_st, BRULION_STATUS_OK);
    let token = tok_val["token"].as_str().unwrap();
    assert_eq!(token.len(), 43);

    let (mask_st, mask_val) = session.host_effect(
        "host_tls_required",
        json!({
            "op": "webhook_mask_paths",
            "text": format!("POST /hooks/{token}")
        }),
    );
    assert_eq!(mask_st, BRULION_STATUS_OK);
    let masked = mask_val["masked"].as_str().unwrap();
    assert!(!masked.contains(token), "token leaked in masked={masked}");
    assert!(masked.contains("…"));
}

#[test]
fn git_process_executor_reads_real_temp_repo_and_blocks_unsafe_args() {
    let repo = unique_temp_dir("git-repo");
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .env("GIT_AUTHOR_NAME", "Jan Kowalski")
            .env("GIT_AUTHOR_EMAIL", "jan@example.com")
            .env("GIT_COMMITTER_NAME", "Jan Kowalski")
            .env("GIT_COMMITTER_EMAIL", "jan@example.com")
            .output()
            .expect("git must be installed");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };

    run(&["init", "-b", "main"]);
    let note = repo.join("Żółw.md");
    std::fs::write(&note, "# Pierwsza wersja\n").unwrap();
    run(&["add", "Żółw.md"]);
    run(&["commit", "-m", "Pierwszy wpis: zażółć gęślą jaźń"]);
    std::fs::write(&note, "# Pierwsza wersja\nDruga linia\n").unwrap();

    let session = SessionGuard::new_memory();
    let repo_str = repo.to_string_lossy().into_owned();

    let (st_status, val_status) = session.host_effect(
        "host_process_runtime_required",
        json!({"op": "git_status", "repoPath": repo_str}),
    );
    assert_eq!(st_status, BRULION_STATUS_OK, "status={val_status}");
    assert_eq!(val_status["branch"]["head"], json!("main"));
    assert_eq!(val_status["entries"].as_array().unwrap().len(), 1);
    assert_eq!(val_status["entries"][0]["path"], json!("Żółw.md"));

    let (st_log, val_log) = session.host_effect(
        "host_process_runtime_required",
        json!({"op": "git_log", "repoPath": repo_str, "limit": 5}),
    );
    assert_eq!(st_log, BRULION_STATUS_OK, "log={val_log}");
    assert_eq!(val_log["count"], json!(1));
    assert_eq!(
        val_log["commits"][0]["subject"],
        json!("Pierwszy wpis: zażółć gęślą jaźń")
    );

    let (st_br, val_br) = session.host_effect(
        "host_process_runtime_required",
        json!({"op": "git_branches", "repoPath": repo_str}),
    );
    assert_eq!(st_br, BRULION_STATUS_OK, "branches={val_br}");
    assert_eq!(val_br["branches"][0]["name"], json!("main"));
    assert_eq!(val_br["branches"][0]["current"], json!(true));

    let (st_diff, val_diff) = session.host_effect(
        "host_process_runtime_required",
        json!({"op": "git_diff", "repoPath": repo_str, "path": "Żółw.md"}),
    );
    assert_eq!(st_diff, BRULION_STATUS_OK, "diff={val_diff}");
    assert_eq!(val_diff["files"][0]["additions"], json!(1));
    assert!(val_diff["patch"].as_str().unwrap().contains("+Druga linia"));

    // Reject option-injection revisions and traversal paths.
    let (bad_rev_st, bad_rev) = session.host_effect(
        "host_process_runtime_required",
        json!({"op": "git_diff", "repoPath": repo_str, "revision": "--exec=id"}),
    );
    assert_eq!(bad_rev_st, BRULION_STATUS_RPC_ERROR);
    assert_eq!(bad_rev["code"], json!("invalid_payload"));

    let (bad_path_st, bad_path) = session.host_effect(
        "host_process_runtime_required",
        json!({"op": "git_diff", "repoPath": repo_str, "path": "../secret.md"}),
    );
    assert_eq!(bad_path_st, BRULION_STATUS_RPC_ERROR);
    assert_eq!(bad_path["code"], json!("invalid_payload"));

    // Arbitrary shell commands are refused.
    let (shell_st, shell_val) = session.host_effect(
        "host_process_runtime_required",
        json!({"op": "code_terminal_exec", "cmd": "id"}),
    );
    assert_eq!(shell_st, BRULION_STATUS_RPC_ERROR);
    assert_eq!(shell_val["code"], json!("unsupported_process_op"));

    let _ = std::fs::remove_dir_all(&repo);
}

#[test]
fn vault_jail_accepts_polish_paths_and_blocks_traversal_and_symlinks() {
    let vault = unique_temp_dir("vault-jail");
    let outside = unique_temp_dir("outside-secret");
    let outside_file = outside.join("secret.txt");
    std::fs::write(&outside_file, "top-secret").unwrap();

    let projekty = vault.join("Projekty");
    std::fs::create_dir_all(&projekty).unwrap();
    let polish_file = projekty.join("Żółw.md");
    std::fs::write(&polish_file, "# Żółw\n").unwrap();

    #[cfg(unix)]
    {
        let escape_link = vault.join("escape-link.md");
        std::os::unix::fs::symlink(&outside_file, &escape_link).expect("create symlink");
    }

    let session = SessionGuard::new_memory();
    let vault_str = vault.to_string_lossy().into_owned();

    // Valid Polish relative path passes.
    let (ok_st, ok_val) = session.host_effect(
        "host_os_adapter_required",
        json!({
            "op": "vault_reveal_path",
            "vaultRoot": vault_str,
            "relPath": "Projekty/Żółw.md"
        }),
    );
    assert_eq!(ok_st, BRULION_STATUS_OK, "ok={ok_val}");
    assert_eq!(ok_val["relPath"], json!("Projekty/Żółw.md"));
    assert_eq!(ok_val["exists"], json!(true));
    assert_eq!(ok_val["symlinkSafe"], json!(true));
    assert_eq!(ok_val["openedExternally"], json!(false));

    for bad_rel in [
        "",
        "/etc/passwd",
        "../outside.md",
        "Projekty/../../etc/passwd",
        "Projekty\\Żółw.md",
        "Projekty/%2e%2e/secret.md",
        "Projekty/%252e%252e/secret.md",
        "a%2fb.md",
        ".brulion/encryption.json",
        ".git/config",
        #[cfg(unix)]
        "escape-link.md",
    ] {
        let (st, val) = session.host_effect(
            "host_os_adapter_required",
            json!({
                "op": "vault_open_external_file",
                "vaultRoot": vault_str,
                "relPath": bad_rel
            }),
        );
        assert_eq!(st, BRULION_STATUS_RPC_ERROR, "expected error for {bad_rel}");
        assert_eq!(
            val["code"],
            json!("vault_jail_violation"),
            "expected vault_jail_violation for {bad_rel}, got {val}"
        );
    }

    let _ = std::fs::remove_dir_all(&vault);
    let _ = std::fs::remove_dir_all(&outside);
}

#[test]
fn app_lock_refuses_sensitive_host_effects_until_unlocked() {
    let session = SessionGuard::new_memory();

    let (v_st, _) = session.rpc("vault.create", json!({"path": "/v", "name": "Test"}));
    assert_eq!(v_st, BRULION_STATUS_OK);

    let (cfg_st, cfg_val) = session.rpc(
        "lock.configure",
        json!({"enabled": true, "method": "pin", "pin": "1234", "idleMinutes": 0}),
    );
    assert_eq!(cfg_st, BRULION_STATUS_OK, "cfg={cfg_val}");

    let (lock_st, lock_val) = session.rpc("lock.lock", json!({}));
    assert_eq!(lock_st, BRULION_STATUS_OK, "lock={lock_val}");
    assert_eq!(lock_val["locked"], json!(true));

    // Sensitive host effects must fail closed with `app_locked`.
    for (kind, payload) in [
        (
            "host_sandbox_vm_required",
            json!({"op": "luau_eval", "code": "return 1"}),
        ),
        (
            "host_tls_required",
            json!({"op": "validate_url", "url": "https://example.com"}),
        ),
        (
            "host_os_adapter_required",
            json!({"op": "vault_reveal_path", "relPath": "Projekty/Żółw.md"}),
        ),
        (
            "host_os_adapter_required",
            json!({"op": "keychain_get", "key": "secret"}),
        ),
    ] {
        let (st, val) = session.host_effect(kind, payload);
        assert_eq!(
            st, BRULION_STATUS_RPC_ERROR,
            "expected lock refusal for {kind}"
        );
        assert_eq!(val["code"], json!("app_locked"), "kind={kind} val={val}");
    }

    // Unlock and verify host effects resume working.
    let (u_st, u_val) = session.rpc("lock.unlock", json!({"pin": "1234"}));
    assert_eq!(u_st, BRULION_STATUS_OK, "unlock={u_val}");
    assert_eq!(u_val["unlocked"], json!(true));

    let (ok_st, ok_val) = session.host_effect(
        "host_sandbox_vm_required",
        json!({"op": "luau_eval", "code": "return 7 * 6"}),
    );
    assert_eq!(ok_st, BRULION_STATUS_OK, "ok={ok_val}");
    assert_eq!(ok_val["value"], json!(42));
}

#[test]
fn keychain_roundtrip_via_isolated_memory_backend_child_process() {
    let exe = std::env::current_exe().expect("current test binary");
    let out = Command::new(exe)
        .env("BRULION_KEYCHAIN_BACKEND", "memory")
        .args(["--ignored", "--exact", "keychain_roundtrip_child"])
        .output()
        .expect("spawn child test");
    assert!(
        out.status.success(),
        "child failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
#[ignore = "invoked by keychain_roundtrip_via_isolated_memory_backend_child_process with BRULION_KEYCHAIN_BACKEND=memory"]
fn keychain_roundtrip_child() {
    let session = SessionGuard::new_memory();
    let scope = "/tmp/brulion-keychain-test-scope";

    let (set_st, set_val) = session.host_effect(
        "host_os_adapter_required",
        json!({
            "op": "keychain_set",
            "scopePath": scope,
            "key": "sync_token",
            "value": "sekret-zażółć-123"
        }),
    );
    assert_eq!(set_st, BRULION_STATUS_OK, "set={set_val}");
    assert_eq!(set_val["stored"], json!(true));

    let (get_st, get_val) = session.host_effect(
        "host_os_adapter_required",
        json!({
            "op": "keychain_get",
            "scopePath": scope,
            "key": "sync_token"
        }),
    );
    assert_eq!(get_st, BRULION_STATUS_OK, "get={get_val}");
    assert_eq!(get_val["found"], json!(true));
    assert_eq!(get_val["value"], json!("sekret-zażółć-123"));

    let (del_st, del_val) = session.host_effect(
        "host_os_adapter_required",
        json!({
            "op": "keychain_delete",
            "scopePath": scope,
            "key": "sync_token"
        }),
    );
    assert_eq!(del_st, BRULION_STATUS_OK, "del={del_val}");
    assert_eq!(del_val["deleted"], json!(true));

    let (get2_st, get2_val) = session.host_effect(
        "host_os_adapter_required",
        json!({
            "op": "keychain_get",
            "scopePath": scope,
            "key": "sync_token"
        }),
    );
    assert_eq!(get2_st, BRULION_STATUS_OK, "get2={get2_val}");
    assert_eq!(get2_val["found"], json!(false));
}

#[test]
fn unattached_runtimes_return_honest_errors_through_c_abi() {
    let session = SessionGuard::new_memory();
    for kind in [
        "host_pty_required",
        "host_stt_runtime_required",
        "host_llm_provider_required",
        "delegate_rust_ffi",
    ] {
        let (st, val) = session.host_effect(kind, json!({}));
        assert_eq!(st, BRULION_STATUS_RPC_ERROR, "expected error for {kind}");
        assert_eq!(val["code"], json!(kind), "kind={kind} val={val}");
    }
}
