//! SSRF-guarded, offline-first archiving command for X, Bluesky, Reddit, YouTube, media/developer
//! embeds, and arbitrary web pages/articles.
//!
//! Security invariants:
//! * Refuses unconditionally while App Lock is active (`locked`) and refuses locked encrypted
//!   (`.mdenc`) notes (`note_locked`).
//! * Refuses automatic archives (`is_auto == true`) unless the device-local `autoSaveLinksOffline`
//!   setting is enabled.
//! * Requires an open vault (`no_vault`).
//! * Strictly allows public `http://` / `https://` URLs with no userinfo or control chars; blocks
//!   loopback, RFC1918, link-local, CGNAT, ULA, `.local`, `.internal`, and obfuscated IPs via
//!   [`brulion_clipper::offline::classify_offline_url`] and
//!   [`crate::media_semantic::verify_resolved_host_is_public`] on the initial URL, every redirect
//!   hop (up to [`MAX_REDIRECTS`]), every enrichment endpoint, and every downloaded image.
//! * Sends zero `Cookie`, `Referer`, or `Authorization` headers (`tauri-plugin-http` is built
//!   without `cookies`, and headers are filtered through
//!   [`crate::link_preview::sanitize_request_headers`]).
//! * Enforces strict `Content-Type` checks, streaming byte caps, and raster image magic-byte
//!   sniffing (`jpg`, `png`, `webp`, `gif`, `avif`; never SVG or HTML).
//! * Writes zero raw untrusted network HTML into notes: social blockquotes are parsed through
//!   `brulion-markdown::{xembed,socialembed}` and re-serialized strictly escaped with zero `<script>`
//!   tags. Images and full archived web pages are written exclusively through `AppBackend`'s RPC
//!   handlers (`page.saveAttachment`, `page.create`, `page.write`) so vault jail, symlink checks,
//!   collision handling, and `VaultChanged` events apply uniformly.

#![forbid(unsafe_code)]

use std::sync::Mutex;
use std::time::Duration;

use brulion_clipper::article::{PictureList, convert_html, replace_picture_tokens};
use brulion_clipper::offline::{
    FetchFormat, FetchStep, MAX_ARCHIVE_IMAGE_BYTES, MAX_ARCHIVE_TOTAL_IMAGE_BYTES,
    MAX_PAGE_IMAGES, MAX_POST_IMAGES, OfflineArchiveKind, OfflineTarget, SocialEnrichment,
    append_saved_images, bluesky_thread_fetch_step, build_fetch_plan, classify_offline_url,
    clippings_folder_for_language, extract_bluesky_at_uri_from_html, extract_readable_html,
    parse_bluesky_thread_json, parse_oembed_payload, parse_reddit_post_json,
    parse_verified_social_oembed_html, parse_verified_x_oembed_html, parse_webpage_preview,
    parse_x_enrichment_json, render_bluesky_offline_blockquote, render_embed_markdown,
    render_reddit_offline_blockquote, render_webpage_archive_note, render_webpage_inline_summary,
    render_x_offline_blockquote, sanitize_archive_title, x_image_fallback_url,
};
use brulion_qt::base64;
use brulion_qurl::{ParsingMode, Url as QUrl};
use brulion_webpicture::{
    MAX_REDIRECTS, attachment_name, is_html_content_type, is_json_content_type, is_private_host,
    redirect_allowed, sniff_format, validate_public_preview_url, web_url,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Runtime, State};
use tauri_plugin_http::reqwest;

use crate::backend::AppBackend;
use crate::link_preview::sanitize_request_headers;
use crate::media_semantic::verify_resolved_host_is_public;

/// Per-request timeout for offline archiving requests (15 seconds).
const ARCHIVE_TIMEOUT_MS: u64 = 15_000;

/// Raster image formats allowed inside archived notes (never SVG or HTML).
const ALLOWED_IMAGE_FORMATS: &[&str] = &["jpg", "png", "webp", "gif", "avif"];

/// Result DTO returned to the frontend from `offline_archive_url`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OfflineArchiveResultDto {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canonical_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive_page_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive_page_title: Option<String>,
    pub saved_images: usize,
    pub failed_images: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl OfflineArchiveResultDto {
    fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            kind: None,
            canonical_url: None,
            title: None,
            author: None,
            site_name: None,
            markdown: None,
            archive_page_id: None,
            archive_page_title: None,
            saved_images: 0,
            failed_images: 0,
            error_code: Some(code.into()),
            error: Some(message.into()),
        }
    }
}

/// Enforces App Lock, locked encrypted (`.mdenc`) note, open vault, and device-local opt-in
/// guards before any DNS lookup, network request, or vault write.
pub(crate) fn guard_archive_access(
    app_locked: bool,
    page_is_locked_encrypted: bool,
    has_vault: bool,
    is_auto: bool,
    auto_save_enabled: bool,
) -> Result<(), String> {
    if app_locked {
        return Err("locked: Application is locked; offline archiving is unavailable".to_owned());
    }
    if page_is_locked_encrypted {
        return Err(
            "note_locked: Encrypted note is locked; offline archiving is unavailable".to_owned(),
        );
    }
    if !has_vault {
        return Err("no_vault: Open a notebook before saving links offline".to_owned());
    }
    if is_auto && !auto_save_enabled {
        return Err("disabled: Automatic offline link archiving is turned off".to_owned());
    }
    Ok(())
}

/// Validates downloaded image bytes as a bounded raster image (never SVG or HTML).
pub(crate) fn validate_archive_image_bytes(data: &[u8]) -> Result<&'static str, String> {
    if data.is_empty() || data.len() > MAX_ARCHIVE_IMAGE_BYTES {
        return Err("Image exceeds allowed size".to_owned());
    }
    let fmt = sniff_format(data);
    if !ALLOWED_IMAGE_FORMATS.contains(&fmt) {
        return Err("Image is not a supported raster format".to_owned());
    }
    Ok(fmt)
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(ARCHIVE_TIMEOUT_MS))
        .build()
        .map_err(|e| format!("Cannot initialize HTTP client: {e}"))
}

async fn fetch_guarded_bytes(
    client: &reqwest::Client,
    initial_url: &str,
    accept: &'static str,
    max_bytes: usize,
    validate_content_type: impl Fn(&str) -> bool,
) -> Result<(String, Vec<u8>), (String, String)> {
    let Some(mut current_qurl) = validate_public_preview_url(initial_url) else {
        return Err((
            "invalid_url".to_owned(),
            "URL must be a public http(s) address without credentials or private host".to_owned(),
        ));
    };
    let mut current_str = current_qurl.to_encoded();
    let raw_headers = [
        ("Accept", accept),
        (
            "User-Agent",
            "Mozilla/5.0 (compatible; BrulionOfflineArchive/1.0)",
        ),
    ];
    let headers = sanitize_request_headers(&raw_headers);

    for _hop in 0..=MAX_REDIRECTS {
        let req_url = reqwest::Url::parse(&current_str)
            .map_err(|_| ("invalid_url".to_owned(), "Invalid request URL".to_owned()))?;

        let url_for_dns = req_url.clone();
        let dns_ok = tauri::async_runtime::spawn_blocking(move || {
            verify_resolved_host_is_public(&url_for_dns)
        })
        .await
        .map_err(|e| ("network".to_owned(), format!("DNS check failed: {e}")))?;
        if let Err(detail) = dns_ok {
            return Err(("invalid_url".to_owned(), detail));
        }

        let mut builder = client.get(req_url.clone());
        for (name, value) in &headers {
            builder = builder.header(*name, *value);
        }

        let mut resp = builder
            .send()
            .await
            .map_err(|e| ("network".to_owned(), e.without_url().to_string()))?;

        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    (
                        "redirect".to_owned(),
                        "Redirect missing Location header".to_owned(),
                    )
                })?;
            let joined = req_url.join(location).map_err(|_| {
                (
                    "redirect".to_owned(),
                    "Invalid redirect target URL".to_owned(),
                )
            })?;
            let next_qurl = web_url(joined.as_str()).ok_or_else(|| {
                (
                    "redirect".to_owned(),
                    "Redirect target is not a valid http(s) URL".to_owned(),
                )
            })?;
            if is_private_host(&next_qurl.host())
                || !redirect_allowed(&current_qurl, &next_qurl, &is_private_host)
            {
                return Err((
                    "redirect".to_owned(),
                    "Refused redirect to private or insecure host".to_owned(),
                ));
            }
            current_str = next_qurl.to_encoded();
            current_qurl = next_qurl;
            continue;
        }

        if !(200..300).contains(&status) {
            return Err(("http".to_owned(), format!("Server returned HTTP {status}")));
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !validate_content_type(content_type) {
            return Err((
                "unsupported_content_type".to_owned(),
                format!("Unsupported content type: {content_type}"),
            ));
        }

        if let Some(len) = resp.content_length()
            && len > max_bytes as u64
        {
            return Err((
                "too_large".to_owned(),
                "Response exceeds size limit".to_owned(),
            ));
        }

        let mut data = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| ("network".to_owned(), e.without_url().to_string()))?
        {
            if data.len().saturating_add(chunk.len()) > max_bytes {
                return Err((
                    "too_large".to_owned(),
                    "Response exceeds size limit".to_owned(),
                ));
            }
            data.extend_from_slice(&chunk);
        }

        return Ok((current_str, data));
    }

    Err(("redirect".to_owned(), "Too many redirects".to_owned()))
}

async fn fetch_step(
    client: &reqwest::Client,
    step: &FetchStep,
) -> Result<(String, Vec<u8>), (String, String)> {
    match step.format {
        FetchFormat::Json => {
            fetch_guarded_bytes(
                client,
                &step.url,
                step.accept,
                step.max_bytes,
                is_json_content_type,
            )
            .await
        }
        FetchFormat::Html => {
            fetch_guarded_bytes(
                client,
                &step.url,
                step.accept,
                step.max_bytes,
                is_html_content_type,
            )
            .await
        }
    }
}

async fn download_raster_image(
    client: &reqwest::Client,
    url: &str,
) -> Result<(Vec<u8>, &'static str), String> {
    let (_final_url, bytes) = fetch_guarded_bytes(
        client,
        url,
        "image/avif,image/webp,image/png,image/jpeg,image/gif,*/*;q=0.5",
        MAX_ARCHIVE_IMAGE_BYTES,
        |ct| {
            let media = ct
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            media.is_empty()
                || media == "application/octet-stream"
                || (media.starts_with("image/") && media != "image/svg+xml")
        },
    )
    .await
    .map_err(|(_, msg)| msg)?;
    let fmt = validate_archive_image_bytes(&bytes)?;
    Ok((bytes, fmt))
}

fn emit_events<R: Runtime>(app: &AppHandle<R>, events: Vec<crate::rpc::ShellEvent>) {
    for ev in events {
        let _ = app.emit(crate::rpc::SHELL_EVENT, &ev);
    }
}

fn save_attachment_to_vault<R: Runtime>(
    app: &AppHandle<R>,
    backend: &State<'_, Mutex<AppBackend>>,
    image_url: &str,
    data: &[u8],
    format: &str,
    for_page_id: Option<&str>,
) -> Result<(String, String), String> {
    let qurl = web_url(image_url)
        .unwrap_or_else(|| QUrl::parse("https://example.invalid/image", ParsingMode::Strict));
    let filename = attachment_name(&qurl, format);
    let mut params = json!({
        "filename": filename,
        "base64Data": base64::encode(data),
    });
    if let Some(page) = for_page_id
        && let Some(obj) = params.as_object_mut()
    {
        obj.insert("forPageId".to_owned(), Value::String(page.to_owned()));
    }
    let (res, events) = {
        let mut guard = backend.lock().unwrap_or_else(|e| e.into_inner());
        let res = guard
            .dispatch("page.saveAttachment", params)
            .map_err(|e| format!("{}: {}", e.code, e.message))?;
        let events = guard.drain_events();
        (res, events)
    };
    emit_events(app, events);
    let path = res
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let embed = res
        .get("embedMarkdown")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if embed.is_empty() {
        return Err("Attachment saved without embed markdown".to_owned());
    }
    Ok((path, embed))
}

async fn download_and_save_images<R: Runtime>(
    app: &AppHandle<R>,
    backend: &State<'_, Mutex<AppBackend>>,
    client: &reqwest::Client,
    urls: &[String],
    for_page_id: Option<&str>,
    max_count: usize,
) -> (Vec<Option<String>>, usize, usize) {
    let mut results = Vec::with_capacity(urls.len());
    let mut saved = 0usize;
    let mut failed = 0usize;
    let mut total_bytes = 0usize;

    for url in urls {
        if saved >= max_count || total_bytes >= MAX_ARCHIVE_TOTAL_IMAGE_BYTES {
            results.push(None);
            failed += 1;
            continue;
        }
        let downloaded = match download_raster_image(client, url).await {
            Ok(res) => Ok((url.clone(), res)),
            Err(err) => {
                if let Some(fallback) = x_image_fallback_url(url) {
                    download_raster_image(client, &fallback)
                        .await
                        .map(|res| (fallback, res))
                } else {
                    Err(err)
                }
            }
        };
        match downloaded {
            Ok((effective_url, (bytes, fmt))) => {
                if total_bytes.saturating_add(bytes.len()) > MAX_ARCHIVE_TOTAL_IMAGE_BYTES {
                    results.push(None);
                    failed += 1;
                    continue;
                }
                match save_attachment_to_vault(
                    app,
                    backend,
                    &effective_url,
                    &bytes,
                    fmt,
                    for_page_id,
                ) {
                    Ok((_path, embed)) => {
                        total_bytes = total_bytes.saturating_add(bytes.len());
                        saved += 1;
                        results.push(Some(embed));
                    }
                    Err(_) => {
                        failed += 1;
                        results.push(None);
                    }
                }
            }
            Err(_) => {
                failed += 1;
                results.push(None);
            }
        }
    }

    (results, saved, failed)
}

fn save_webpage_archive_note<R: Runtime>(
    app: &AppHandle<R>,
    backend: &State<'_, Mutex<AppBackend>>,
    folder: &str,
    base_title: &str,
    content: &str,
) -> Result<(String, String), String> {
    let (created, events) = {
        let mut guard = backend.lock().unwrap_or_else(|e| e.into_inner());
        // Ensure folder exists (idempotent failure ignored if already present).
        let _ = guard.dispatch("folder.create", json!({ "name": folder }));
        let created = guard
            .dispatch(
                "page.create",
                json!({
                    "title": base_title,
                    "folderId": folder,
                }),
            )
            .map_err(|e| format!("{}: {}", e.code, e.message))?;
        let page_id = created
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "page.create returned no id".to_owned())?
            .to_owned();
        let page_title = created
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(base_title)
            .to_owned();
        let base_content = created.get("content").and_then(Value::as_str).unwrap_or("");
        let _ = guard
            .dispatch(
                "page.write",
                json!({
                    "pageId": page_id,
                    "content": content,
                    "baseContent": base_content,
                    "title": page_title,
                }),
            )
            .map_err(|e| format!("{}: {}", e.code, e.message))?;
        let events = guard.drain_events();
        ((page_id, page_title), events)
    };
    emit_events(app, events);
    Ok(created)
}

fn current_language_and_date(backend: &State<'_, Mutex<AppBackend>>) -> (String, String) {
    let guard = backend.lock().unwrap_or_else(|e| e.into_inner());
    let snap = guard.settings_snapshot();
    let lang = match snap.language {
        brulion_app_shell::UiLanguage::Pl => "pl",
        brulion_app_shell::UiLanguage::De => "de",
        brulion_app_shell::UiLanguage::En => "en",
    };
    let today = jiff::tz::TimeZone::system()
        .to_datetime(jiff::Timestamp::now())
        .date()
        .to_string();
    (lang.to_owned(), today)
}

/// Archives a public `http(s)` URL offline into canonical Markdown (and vault `assets/` images),
/// creating a full archived page in `Clippings`/`Wycinki`/`Ausschnitte` for substantive web pages.
#[tauri::command]
pub async fn offline_archive_url<R: Runtime>(
    app: AppHandle<R>,
    backend: State<'_, Mutex<AppBackend>>,
    url: String,
    is_auto: Option<bool>,
    page_path: Option<String>,
    create_archive_page: Option<bool>,
) -> Result<OfflineArchiveResultDto, String> {
    let (app_locked, note_locked, has_vault, auto_save_enabled) = {
        let guard = backend.lock().unwrap_or_else(|e| e.into_inner());
        let note_locked = page_path
            .as_deref()
            .is_some_and(|p| guard.is_encrypted_note_locked(p));
        (
            guard.is_locked(),
            note_locked,
            guard.active_vault_path().is_some(),
            guard.auto_save_links_offline(),
        )
    };
    guard_archive_access(
        app_locked,
        note_locked,
        has_vault,
        is_auto.unwrap_or(false),
        auto_save_enabled,
    )?;

    let Some(target) = classify_offline_url(&url) else {
        return Ok(OfflineArchiveResultDto::error(
            "invalid_url",
            "URL must be a public http(s) page or post without credentials or private host",
        ));
    };

    let client = match build_http_client() {
        Ok(c) => c,
        Err(msg) => return Ok(OfflineArchiveResultDto::error("network", msg)),
    };

    let plan = build_fetch_plan(&target);
    let for_page_id = page_path.as_deref();

    match target.kind {
        OfflineArchiveKind::XPost => {
            archive_x_post(
                &app,
                &backend,
                &client,
                &target,
                &plan.primary,
                &plan.enrichment_steps(),
                for_page_id,
            )
            .await
        }
        OfflineArchiveKind::BlueskyPost => {
            archive_bluesky_post(
                &app,
                &backend,
                &client,
                &target,
                &plan.primary,
                plan.enrichment.as_ref(),
                for_page_id,
            )
            .await
        }
        OfflineArchiveKind::RedditPost => {
            archive_reddit_post(
                &app,
                &backend,
                &client,
                &target,
                &plan.primary,
                plan.enrichment.as_ref(),
                for_page_id,
            )
            .await
        }
        OfflineArchiveKind::YouTube | OfflineArchiveKind::Media => {
            archive_media_oembed(&app, &backend, &client, &target, &plan.primary, for_page_id).await
        }
        OfflineArchiveKind::Developer | OfflineArchiveKind::WebPage => {
            archive_webpage(
                &app,
                &backend,
                &client,
                &target,
                &plan.primary,
                for_page_id,
                create_archive_page.unwrap_or(true),
            )
            .await
        }
    }
}

async fn archive_x_post<R: Runtime>(
    app: &AppHandle<R>,
    backend: &State<'_, Mutex<AppBackend>>,
    client: &reqwest::Client,
    target: &OfflineTarget,
    primary: &FetchStep,
    enrichment_steps: &[&FetchStep],
    for_page_id: Option<&str>,
) -> Result<OfflineArchiveResultDto, String> {
    let oembed = fetch_step(client, primary)
        .await
        .ok()
        .and_then(|(_, bytes)| parse_oembed_payload(&bytes));
    let parsed_bq = oembed
        .as_ref()
        .and_then(|o| o.html.as_deref())
        .and_then(parse_verified_x_oembed_html);
    let mut enrichment: Option<SocialEnrichment> = None;
    for step in enrichment_steps {
        if let Ok((_, bytes)) = fetch_step(client, step).await
            && let Some(parsed) = parse_x_enrichment_json(&bytes)
        {
            enrichment = Some(parsed);
            break;
        }
    }

    if parsed_bq.is_none() && enrichment.is_none() {
        return Ok(OfflineArchiveResultDto::error(
            "fetch_failed",
            "Could not retrieve X post metadata",
        ));
    }

    let img_urls = enrichment
        .as_ref()
        .map(|e| e.image_urls.as_slice())
        .unwrap_or(&[]);
    let (saved_opt, saved_images, failed_images) =
        download_and_save_images(app, backend, client, img_urls, for_page_id, MAX_POST_IMAGES)
            .await;
    let embeds: Vec<String> = saved_opt.into_iter().flatten().collect();

    let bq = render_x_offline_blockquote(
        &target.canonical_url,
        parsed_bq.as_ref(),
        enrichment.as_ref(),
    );
    let markdown = append_saved_images(&bq, &embeds);
    let author = parsed_bq
        .as_ref()
        .and_then(|p| p.author_name.clone())
        .or_else(|| enrichment.as_ref().and_then(|e| e.author_name.clone()))
        .or_else(|| target.author_handle.clone());

    Ok(OfflineArchiveResultDto {
        ok: true,
        kind: Some(target.kind.as_str().to_owned()),
        canonical_url: Some(target.canonical_url.clone()),
        title: None,
        author,
        site_name: Some("X".to_owned()),
        markdown: Some(markdown),
        archive_page_id: None,
        archive_page_title: None,
        saved_images,
        failed_images,
        error_code: None,
        error: None,
    })
}

async fn archive_bluesky_post<R: Runtime>(
    app: &AppHandle<R>,
    backend: &State<'_, Mutex<AppBackend>>,
    client: &reqwest::Client,
    target: &OfflineTarget,
    primary: &FetchStep,
    default_enrichment: Option<&FetchStep>,
    for_page_id: Option<&str>,
) -> Result<OfflineArchiveResultDto, String> {
    let oembed = fetch_step(client, primary)
        .await
        .ok()
        .and_then(|(_, bytes)| parse_oembed_payload(&bytes));
    let html_at_uri = oembed
        .as_ref()
        .and_then(|o| o.html.as_deref())
        .and_then(extract_bluesky_at_uri_from_html);
    let at_uri = html_at_uri.or_else(|| target.at_uri.clone());
    let parsed_bq = oembed
        .as_ref()
        .and_then(|o| o.html.as_deref())
        .and_then(parse_verified_social_oembed_html);

    let step_override = at_uri.as_deref().map(bluesky_thread_fetch_step);
    let effective_step = step_override.as_ref().or(default_enrichment);
    let enrichment = if let Some(step) = effective_step {
        fetch_step(client, step)
            .await
            .ok()
            .and_then(|(_, bytes)| parse_bluesky_thread_json(&bytes))
    } else {
        None
    };

    if parsed_bq.is_none() && enrichment.is_none() {
        return Ok(OfflineArchiveResultDto::error(
            "fetch_failed",
            "Could not retrieve Bluesky post metadata",
        ));
    }

    let img_urls = enrichment
        .as_ref()
        .map(|e| e.image_urls.as_slice())
        .unwrap_or(&[]);
    let (saved_opt, saved_images, failed_images) =
        download_and_save_images(app, backend, client, img_urls, for_page_id, MAX_POST_IMAGES)
            .await;
    let embeds: Vec<String> = saved_opt.into_iter().flatten().collect();

    let bq = render_bluesky_offline_blockquote(
        &target.canonical_url,
        at_uri.as_deref(),
        parsed_bq.as_ref(),
        enrichment.as_ref(),
    );
    let markdown = append_saved_images(&bq, &embeds);
    let author = parsed_bq
        .as_ref()
        .and_then(|p| p.author_name.clone())
        .or_else(|| enrichment.as_ref().and_then(|e| e.author_name.clone()))
        .or_else(|| target.author_handle.clone());

    Ok(OfflineArchiveResultDto {
        ok: true,
        kind: Some(target.kind.as_str().to_owned()),
        canonical_url: Some(target.canonical_url.clone()),
        title: None,
        author,
        site_name: Some("Bluesky".to_owned()),
        markdown: Some(markdown),
        archive_page_id: None,
        archive_page_title: None,
        saved_images,
        failed_images,
        error_code: None,
        error: None,
    })
}

async fn archive_reddit_post<R: Runtime>(
    app: &AppHandle<R>,
    backend: &State<'_, Mutex<AppBackend>>,
    client: &reqwest::Client,
    target: &OfflineTarget,
    primary: &FetchStep,
    enrichment_step: Option<&FetchStep>,
    for_page_id: Option<&str>,
) -> Result<OfflineArchiveResultDto, String> {
    let oembed = fetch_step(client, primary)
        .await
        .ok()
        .and_then(|(_, bytes)| parse_oembed_payload(&bytes));
    let parsed_bq = oembed
        .as_ref()
        .and_then(|o| o.html.as_deref())
        .and_then(parse_verified_social_oembed_html);
    let enrichment = if let Some(step) = enrichment_step {
        fetch_step(client, step)
            .await
            .ok()
            .and_then(|(_, bytes)| parse_reddit_post_json(&bytes))
    } else {
        None
    };

    if parsed_bq.is_none() && enrichment.is_none() {
        return Ok(OfflineArchiveResultDto::error(
            "fetch_failed",
            "Could not retrieve Reddit post metadata",
        ));
    }

    let img_urls = enrichment
        .as_ref()
        .map(|e| e.image_urls.as_slice())
        .unwrap_or(&[]);
    let (saved_opt, saved_images, failed_images) =
        download_and_save_images(app, backend, client, img_urls, for_page_id, MAX_POST_IMAGES)
            .await;
    let embeds: Vec<String> = saved_opt.into_iter().flatten().collect();

    let bq = render_reddit_offline_blockquote(
        &target.canonical_url,
        target.community.as_deref(),
        parsed_bq.as_ref(),
        enrichment.as_ref(),
    );
    let markdown = append_saved_images(&bq, &embeds);
    let title = parsed_bq
        .as_ref()
        .and_then(|p| p.title.clone())
        .or_else(|| enrichment.as_ref().and_then(|e| e.title.clone()));
    let author = parsed_bq
        .as_ref()
        .and_then(|p| p.author_handle.clone())
        .or_else(|| enrichment.as_ref().and_then(|e| e.author_handle.clone()));

    Ok(OfflineArchiveResultDto {
        ok: true,
        kind: Some(target.kind.as_str().to_owned()),
        canonical_url: Some(target.canonical_url.clone()),
        title,
        author,
        site_name: Some("Reddit".to_owned()),
        markdown: Some(markdown),
        archive_page_id: None,
        archive_page_title: None,
        saved_images,
        failed_images,
        error_code: None,
        error: None,
    })
}

async fn archive_media_oembed<R: Runtime>(
    app: &AppHandle<R>,
    backend: &State<'_, Mutex<AppBackend>>,
    client: &reqwest::Client,
    target: &OfflineTarget,
    primary: &FetchStep,
    for_page_id: Option<&str>,
) -> Result<OfflineArchiveResultDto, String> {
    let (_url, bytes) = match fetch_step(client, primary).await {
        Ok(res) => res,
        Err((code, msg)) => return Ok(OfflineArchiveResultDto::error(code, msg)),
    };
    let Some(oembed) = parse_oembed_payload(&bytes) else {
        return Ok(OfflineArchiveResultDto::error(
            "no_metadata",
            "Could not parse media metadata",
        ));
    };

    let thumb_urls: Vec<String> = oembed.thumbnail_url.into_iter().collect();
    let (saved_opt, saved_images, failed_images) =
        download_and_save_images(app, backend, client, &thumb_urls, for_page_id, 1).await;
    let embeds: Vec<String> = saved_opt.into_iter().flatten().collect();

    let primary_md = render_embed_markdown(
        &target.canonical_url,
        oembed.title.as_deref(),
        oembed.author_name.as_deref(),
        oembed.provider_name.as_deref().unwrap_or(&target.provider),
    );
    let markdown = append_saved_images(&primary_md, &embeds);

    Ok(OfflineArchiveResultDto {
        ok: true,
        kind: Some(target.kind.as_str().to_owned()),
        canonical_url: Some(target.canonical_url.clone()),
        title: oembed.title,
        author: oembed.author_name,
        site_name: oembed.provider_name,
        markdown: Some(markdown),
        archive_page_id: None,
        archive_page_title: None,
        saved_images,
        failed_images,
        error_code: None,
        error: None,
    })
}

async fn archive_webpage<R: Runtime>(
    app: &AppHandle<R>,
    backend: &State<'_, Mutex<AppBackend>>,
    client: &reqwest::Client,
    target: &OfflineTarget,
    primary: &FetchStep,
    for_page_id: Option<&str>,
    create_archive_page: bool,
) -> Result<OfflineArchiveResultDto, String> {
    let (final_url, bytes) = match fetch_step(client, primary).await {
        Ok(res) => res,
        Err((code, msg)) => return Ok(OfflineArchiveResultDto::error(code, msg)),
    };
    let raw_html = String::from_utf8_lossy(&bytes);
    let preview = parse_webpage_preview(&raw_html, &final_url);
    let host = web_url(&final_url)
        .map(|u| u.host().trim_start_matches("www.").to_owned())
        .unwrap_or_else(|| "web".to_owned());
    let title = preview
        .title
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| host.clone());

    if target.kind == OfflineArchiveKind::Developer {
        let thumb_urls: Vec<String> = preview.image_url.into_iter().collect();
        let (saved_opt, saved_images, failed_images) =
            download_and_save_images(app, backend, client, &thumb_urls, for_page_id, 1).await;
        let embeds: Vec<String> = saved_opt.into_iter().flatten().collect();
        let primary_md = render_embed_markdown(
            &target.canonical_url,
            Some(&title),
            preview.site_name.as_deref(),
            &target.provider,
        );
        return Ok(OfflineArchiveResultDto {
            ok: true,
            kind: Some(target.kind.as_str().to_owned()),
            canonical_url: Some(target.canonical_url.clone()),
            title: Some(title),
            author: None,
            site_name: preview.site_name,
            markdown: Some(append_saved_images(&primary_md, &embeds)),
            archive_page_id: None,
            archive_page_title: None,
            saved_images,
            failed_images,
            error_code: None,
            error: None,
        });
    }

    let readable_html = extract_readable_html(&raw_html);
    let base_qurl = QUrl::parse(&final_url, ParsingMode::Strict);
    let mut pictures = PictureList::new();
    let converted = convert_html(&readable_html, &base_qurl, &mut pictures, false);

    let picture_urls: Vec<String> = pictures
        .pictures()
        .iter()
        .take(MAX_PAGE_IMAGES)
        .filter_map(|p| validate_public_preview_url(&p.source).map(|u| u.to_encoded()))
        .collect();
    let (saved_slots, saved_images, failed_images) = download_and_save_images(
        app,
        backend,
        client,
        &picture_urls,
        for_page_id,
        MAX_PAGE_IMAGES,
    )
    .await;

    let body_md = replace_picture_tokens(&converted.markdown, &|idx, in_link| {
        let Some(pic) = pictures.pictures().get(idx) else {
            return String::new();
        };
        let saved = saved_slots.get(idx).and_then(|s| s.as_deref());
        if let Some(embed) = saved {
            return embed.to_owned();
        }
        if in_link {
            format!("[{}]({})", pic.alt, pic.source)
        } else {
            format!("![{}]({})", pic.alt, pic.source)
        }
    });

    // Save cover thumbnail if no body image was saved.
    let mut cover_embed = saved_slots.iter().flatten().next().cloned();
    let mut total_saved = saved_images;
    let mut total_failed = failed_images;
    if cover_embed.is_none()
        && let Some(og_img) = preview.image_url.as_deref()
        && validate_public_preview_url(og_img).is_some()
    {
        let (cov, s, f) =
            download_and_save_images(app, backend, client, &[og_img.to_owned()], for_page_id, 1)
                .await;
        total_saved += s;
        total_failed += f;
        cover_embed = cov.into_iter().flatten().next();
    }

    let (lang, today) = current_language_and_date(backend);
    let folder = clippings_folder_for_language(&lang);
    let body_len = body_md.trim().chars().count();
    let mut archive_page_id = None;
    let mut archive_page_title = None;
    let mut archive_link_target = None;

    if create_archive_page && body_len >= 80 {
        let safe_title = sanitize_archive_title(&title, &host);
        let note_content = render_webpage_archive_note(
            &final_url,
            &title,
            None,
            preview.site_name.as_deref(),
            None,
            &today,
            &body_md,
        );
        if let Ok((pid, ptitle)) =
            save_webpage_archive_note(app, backend, folder, &safe_title, &note_content)
        {
            let link = pid.strip_suffix(".md").unwrap_or(&pid).to_owned();
            archive_page_id = Some(pid);
            archive_page_title = Some(ptitle);
            archive_link_target = Some(link);
        }
    }

    let inline_md = render_webpage_inline_summary(
        &final_url,
        &title,
        preview.site_name.as_deref(),
        preview.description.as_deref(),
        archive_link_target.as_deref(),
        cover_embed.as_deref(),
    );

    Ok(OfflineArchiveResultDto {
        ok: true,
        kind: Some(target.kind.as_str().to_owned()),
        canonical_url: Some(final_url),
        title: Some(title),
        author: None,
        site_name: preview.site_name,
        markdown: Some(inline_md),
        archive_page_id,
        archive_page_title,
        saved_images: total_saved,
        failed_images: total_failed,
        error_code: None,
        error: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_refuses_lock_encrypted_no_vault_and_disabled_auto() {
        assert!(
            guard_archive_access(true, false, true, false, true)
                .unwrap_err()
                .starts_with("locked:")
        );
        assert!(
            guard_archive_access(false, true, true, false, true)
                .unwrap_err()
                .starts_with("note_locked:")
        );
        assert!(
            guard_archive_access(false, false, false, false, true)
                .unwrap_err()
                .starts_with("no_vault:")
        );
        assert!(
            guard_archive_access(false, false, true, true, false)
                .unwrap_err()
                .starts_with("disabled:")
        );
        assert!(guard_archive_access(false, false, true, false, false).is_ok());
        assert!(guard_archive_access(false, false, true, true, true).is_ok());
    }

    #[test]
    fn image_validation_rejects_svg_and_oversized_accepts_png() {
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>";
        assert!(validate_archive_image_bytes(svg).is_err());
        let png = [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R',
        ];
        assert_eq!(validate_archive_image_bytes(&png).unwrap(), "png");
        let oversized = vec![0xffu8; MAX_ARCHIVE_IMAGE_BYTES + 1];
        assert!(validate_archive_image_bytes(&oversized).is_err());
    }

    #[test]
    fn offline_target_blocks_loopback_and_private_urls() {
        assert!(classify_offline_url("http://127.0.0.1:8080/secret").is_none());
        assert!(classify_offline_url("http://localhost/admin").is_none());
        assert!(classify_offline_url("http://192.168.0.1/status").is_none());
        assert!(classify_offline_url("https://user:pass@x.com/u/status/1").is_none());
        assert!(classify_offline_url("https://x.com/user/status/123456").is_some());
    }

    #[test]
    fn x_plan_has_multi_step_enrichment_and_pbs_fallback_helper() {
        let target = classify_offline_url("https://x.com/TheEllenShow/status/440322224407314432")
            .expect("x post");
        let plan = build_fetch_plan(&target);
        let steps = plan.enrichment_steps();
        assert_eq!(steps.len(), 3);
        assert_eq!(
            steps[0].url,
            "https://api.fxtwitter.com/status/440322224407314432"
        );
        assert_eq!(
            steps[1].url,
            "https://api.vxtwitter.com/i/status/440322224407314432"
        );
        assert!(
            steps[2].url.starts_with(
                "https://cdn.syndication.twimg.com/tweet-result?id=440322224407314432"
            )
        );
        assert!(steps[2].url.contains("&token="));

        assert_eq!(
            x_image_fallback_url("https://pbs.twimg.com/media/BhxWutnCEAAtEQ6.jpg?name=orig"),
            Some("https://pbs.twimg.com/media/BhxWutnCEAAtEQ6.jpg?name=large".to_owned())
        );
        assert!(x_image_fallback_url("https://evil.example/a.jpg?name=orig").is_none());
    }
}
