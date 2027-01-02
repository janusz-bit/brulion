//! `clip archive <url>`: SSRF-guarded offline archiving of X, Bluesky, Reddit, YouTube, media,
//! developer embeds, and arbitrary web pages into Markdown and vault `assets/` attachments.
//! Exposed to AI agents via MCP as `brulion_clip_archive`.

use std::io::Read;
use std::net::{IpAddr, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use brulion_clipper::article::{PictureList, convert_html, replace_picture_tokens};
use brulion_clipper::offline::{
    FetchFormat, FetchStep, MAX_ARCHIVE_IMAGE_BYTES, MAX_ARCHIVE_TOTAL_IMAGE_BYTES,
    MAX_PAGE_IMAGES, MAX_POST_IMAGES, OfflineArchiveKind, SocialEnrichment, append_saved_images,
    bluesky_thread_fetch_step, build_fetch_plan, classify_offline_url,
    clippings_folder_for_language, extract_bluesky_at_uri_from_html, extract_readable_html,
    parse_bluesky_thread_json, parse_oembed_payload, parse_reddit_post_json,
    parse_verified_social_oembed_html, parse_verified_x_oembed_html, parse_webpage_preview,
    parse_x_enrichment_json, render_bluesky_offline_blockquote, render_embed_markdown,
    render_reddit_offline_blockquote, render_webpage_archive_note, render_webpage_inline_summary,
    render_x_offline_blockquote, sanitize_archive_title, x_image_fallback_url,
};
use brulion_dates::UiLocale;
use brulion_notebook::{append_block, day_note, new_page_text, planned_page};
use brulion_qtjson::Object;
use brulion_qurl::{ParsingMode, Url};
use brulion_util::paths;
use brulion_vault::ChangeSource;
use brulion_webpicture::{
    MAX_REDIRECTS, attachment_name, is_html_content_type, is_json_content_type, is_private_host,
    redirect_allowed, sniff_format, validate_public_preview_url, web_url,
};
use ureq::tls::{TlsConfig, TlsProvider};

use crate::commands::common::insert_under;
use crate::commands::serve_sync::{ring_provider, root_certs};
use crate::context::Call;
use crate::types::{CommandResult, EXIT_INTERNAL, EXIT_UNAVAILABLE, EXIT_USAGE};

const ARCHIVE_TIMEOUT: Duration = Duration::from_secs(15);
const ALLOWED_IMAGE_FORMATS: &[&str] = &["jpg", "png", "webp", "gif", "avif"];

fn build_agent() -> ureq::Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(root_certs())
        .unversioned_rustls_crypto_provider(Arc::new(ring_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(ARCHIVE_TIMEOUT))
        .user_agent("Mozilla/5.0 (compatible; BrulionOfflineArchive/1.0)")
        .build()
        .new_agent()
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || oct[0] == 0
                || (oct[0] == 100 && (oct[1] & 0xC0) == 64))
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(mapped));
            }
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || v6.is_unicast_link_local())
        }
    }
}

fn verify_dns_public(url: &Url) -> Result<(), String> {
    let host = url.host();
    if host.is_empty() || is_private_host(&host) {
        return Err("Refused private or local host".to_owned());
    }
    let port = if url.port() > 0 {
        u16::try_from(url.port()).unwrap_or(443)
    } else if url.scheme() == "https" {
        443
    } else {
        80
    };
    let clean_host = host.trim_start_matches('[').trim_end_matches(']');
    let addrs = (clean_host, port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS lookup failed: {e}"))?;
    let mut saw_any = false;
    for addr in addrs {
        saw_any = true;
        if !is_public_ip(addr.ip()) {
            return Err("Refused host resolving to private or loopback IP".to_owned());
        }
    }
    if !saw_any {
        return Err("Host resolved to no IP addresses".to_owned());
    }
    Ok(())
}

fn fetch_guarded_bytes(
    agent: &ureq::Agent,
    initial_url: &str,
    accept: &str,
    max_bytes: usize,
    validate_ct: impl Fn(&str) -> bool,
) -> Result<(String, Vec<u8>), String> {
    let Some(mut current_qurl) = validate_public_preview_url(initial_url) else {
        return Err(
            "URL must be a public http(s) address without credentials or private host".to_owned(),
        );
    };
    let mut current = current_qurl.to_encoded();

    for _hop in 0..=MAX_REDIRECTS {
        verify_dns_public(&current_qurl)?;
        let resp = agent
            .get(&current)
            .header("Accept", accept)
            .call()
            .map_err(|e| format!("Request failed: {e}"))?;
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let loc = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "Redirect missing Location header".to_owned())?;
            let rel = Url::parse(loc, ParsingMode::Tolerant);
            let next = if rel.is_relative() {
                current_qurl.resolved(&rel)
            } else {
                rel
            };
            let next_str = next.to_encoded();
            let next_qurl = web_url(&next_str)
                .ok_or_else(|| "Redirect target is not a valid http(s) URL".to_owned())?;
            if is_private_host(&next_qurl.host())
                || !redirect_allowed(&current_qurl, &next_qurl, &is_private_host)
            {
                return Err("Refused redirect to private or insecure host".to_owned());
            }
            current = next_qurl.to_encoded();
            current_qurl = next_qurl;
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(format!("Server returned HTTP {status}"));
        }
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !validate_ct(ct) {
            return Err(format!("Unsupported content type: {ct}"));
        }
        if let Some(len) = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<usize>().ok())
            && len > max_bytes
        {
            return Err("Response exceeds allowed size".to_owned());
        }
        let mut reader = resp.into_body().into_reader().take((max_bytes + 1) as u64);
        let mut data = Vec::new();
        reader
            .read_to_end(&mut data)
            .map_err(|e| format!("Failed reading response: {e}"))?;
        if data.len() > max_bytes {
            return Err("Response exceeds allowed size".to_owned());
        }
        return Ok((current, data));
    }

    Err("Too many redirects".to_owned())
}

fn fetch_step(agent: &ureq::Agent, step: &FetchStep) -> Result<(String, Vec<u8>), String> {
    match step.format {
        FetchFormat::Json => fetch_guarded_bytes(
            agent,
            &step.url,
            step.accept,
            step.max_bytes,
            is_json_content_type,
        ),
        FetchFormat::Html => fetch_guarded_bytes(
            agent,
            &step.url,
            step.accept,
            step.max_bytes,
            is_html_content_type,
        ),
    }
}

fn download_and_save_images(
    call: &mut Call<'_>,
    agent: &ureq::Agent,
    urls: &[String],
    max_count: usize,
    enabled: bool,
    preview: bool,
) -> (Vec<Option<String>>, usize, usize) {
    if !enabled || preview || urls.is_empty() {
        return (vec![None; urls.len()], 0, 0);
    }
    let attachments = match call.nb() {
        Some(nb) => paths::normalize(&nb.vault().config().attachments_folder),
        None => return (vec![None; urls.len()], 0, 0),
    };
    let mut out = Vec::with_capacity(urls.len());
    let mut saved = 0usize;
    let mut failed = 0usize;
    let mut total_bytes = 0usize;

    for url in urls {
        if saved >= max_count || total_bytes >= MAX_ARCHIVE_TOTAL_IMAGE_BYTES {
            out.push(None);
            failed += 1;
            continue;
        }
        let fetch_and_validate = |candidate: &str| -> Option<(String, Vec<u8>, &'static str)> {
            let (_, bytes) = fetch_guarded_bytes(
                agent,
                candidate,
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
            .ok()?;
            let fmt = sniff_format(&bytes);
            if !ALLOWED_IMAGE_FORMATS.contains(&fmt) {
                return None;
            }
            Some((candidate.to_owned(), bytes, fmt))
        };
        let Some((effective_url, bytes, fmt)) = fetch_and_validate(url)
            .or_else(|| x_image_fallback_url(url).and_then(|fb| fetch_and_validate(&fb)))
        else {
            out.push(None);
            failed += 1;
            continue;
        };
        if total_bytes.saturating_add(bytes.len()) > MAX_ARCHIVE_TOTAL_IMAGE_BYTES {
            out.push(None);
            failed += 1;
            continue;
        }
        let qurl = web_url(&effective_url)
            .unwrap_or_else(|| Url::parse("https://example.invalid/image", ParsingMode::Strict));
        let name = attachment_name(&qurl, fmt);
        let dest = paths::join(&attachments, &name);
        let created = match call.nb() {
            Some(nb) => nb.vault().create_binary(&dest, &bytes, ChangeSource::User),
            None => String::new(),
        };
        if created.is_empty() {
            out.push(None);
            failed += 1;
        } else {
            total_bytes = total_bytes.saturating_add(bytes.len());
            saved += 1;
            out.push(Some(format!("![[{}]]", paths::basename(&created))));
        }
    }

    (out, saved, failed)
}

fn lang_code(call: &mut Call<'_>) -> &'static str {
    match call.ctx.locale() {
        UiLocale::Polish => "pl",
        UiLocale::German => "de",
        UiLocale::English => "en",
    }
}

/// `clip archive <url>`: archives a public post or web page offline into Markdown and attachments.
pub(crate) fn clip_archive(call: &mut Call<'_>) -> CommandResult {
    let raw_url = call.str("url");
    if raw_url.trim().is_empty() {
        return call.fail(
            EXIT_USAGE,
            "missing_url",
            "Pass a public http(s) URL to archive offline",
            Object::new(),
        );
    }
    let Some(target) = classify_offline_url(&raw_url) else {
        return call.fail(
            EXIT_USAGE,
            "invalid_url",
            "URL must be a public http(s) page or post without credentials or private host",
            Object::new(),
        );
    };

    let preview = call.flag("preview");
    let save_images = !call.flag("noImages");
    let place_raw = if call.has("place") {
        call.str("place")
    } else if target.kind == OfflineArchiveKind::WebPage {
        "page".to_owned()
    } else {
        "inline".to_owned()
    };
    let folder_override = if call.has("folder") {
        let f = call.str("folder");
        Some(if f == "." { String::new() } else { f })
    } else {
        None
    };

    if !preview && place_raw != "inline" && !call.lock() {
        return call.failed();
    }

    let agent = build_agent();
    let plan = build_fetch_plan(&target);
    let saved_images;
    let failed_images;
    let title;
    let mut full_note_md: Option<String> = None;
    let inline_md: String;

    match target.kind {
        OfflineArchiveKind::XPost => {
            let oembed = fetch_step(&agent, &plan.primary)
                .ok()
                .and_then(|(_, b)| parse_oembed_payload(&b));
            let parsed_bq = oembed
                .as_ref()
                .and_then(|o| o.html.as_deref())
                .and_then(parse_verified_x_oembed_html);
            let mut enr: Option<SocialEnrichment> = None;
            for step in plan.enrichment_steps() {
                if let Ok((_, b)) = fetch_step(&agent, step)
                    && let Some(parsed) = parse_x_enrichment_json(&b)
                {
                    enr = Some(parsed);
                    break;
                }
            }
            if parsed_bq.is_none() && enr.is_none() {
                return call.fail(
                    EXIT_UNAVAILABLE,
                    "fetch_failed",
                    "Could not retrieve X post metadata",
                    Object::new(),
                );
            }
            let imgs = enr.as_ref().map(|e| e.image_urls.as_slice()).unwrap_or(&[]);
            let (slots, s, f) =
                download_and_save_images(call, &agent, imgs, MAX_POST_IMAGES, save_images, preview);
            saved_images = s;
            failed_images = f;
            let embeds: Vec<String> = slots.into_iter().flatten().collect();
            let bq = render_x_offline_blockquote(
                &target.canonical_url,
                parsed_bq.as_ref(),
                enr.as_ref(),
            );
            inline_md = append_saved_images(&bq, &embeds);
            title = format!("X post {}", target.item_id.as_deref().unwrap_or(""))
                .trim()
                .to_owned();
        }
        OfflineArchiveKind::BlueskyPost => {
            let oembed = fetch_step(&agent, &plan.primary)
                .ok()
                .and_then(|(_, b)| parse_oembed_payload(&b));
            let html_uri = oembed
                .as_ref()
                .and_then(|o| o.html.as_deref())
                .and_then(extract_bluesky_at_uri_from_html);
            let at_uri = html_uri.or_else(|| target.at_uri.clone());
            let parsed_bq = oembed
                .as_ref()
                .and_then(|o| o.html.as_deref())
                .and_then(parse_verified_social_oembed_html);
            let step_override = at_uri.as_deref().map(bluesky_thread_fetch_step);
            let effective = step_override.as_ref().or(plan.enrichment.as_ref());
            let enr = effective
                .and_then(|s| fetch_step(&agent, s).ok())
                .and_then(|(_, b)| parse_bluesky_thread_json(&b));
            if parsed_bq.is_none() && enr.is_none() {
                return call.fail(
                    EXIT_UNAVAILABLE,
                    "fetch_failed",
                    "Could not retrieve Bluesky post metadata",
                    Object::new(),
                );
            }
            let imgs = enr.as_ref().map(|e| e.image_urls.as_slice()).unwrap_or(&[]);
            let (slots, s, f) =
                download_and_save_images(call, &agent, imgs, MAX_POST_IMAGES, save_images, preview);
            saved_images = s;
            failed_images = f;
            let embeds: Vec<String> = slots.into_iter().flatten().collect();
            let bq = render_bluesky_offline_blockquote(
                &target.canonical_url,
                at_uri.as_deref(),
                parsed_bq.as_ref(),
                enr.as_ref(),
            );
            inline_md = append_saved_images(&bq, &embeds);
            title = "Bluesky post".to_owned();
        }
        OfflineArchiveKind::RedditPost => {
            let oembed = fetch_step(&agent, &plan.primary)
                .ok()
                .and_then(|(_, b)| parse_oembed_payload(&b));
            let parsed_bq = oembed
                .as_ref()
                .and_then(|o| o.html.as_deref())
                .and_then(parse_verified_social_oembed_html);
            let enr = plan
                .enrichment
                .as_ref()
                .and_then(|s| fetch_step(&agent, s).ok())
                .and_then(|(_, b)| parse_reddit_post_json(&b));
            if parsed_bq.is_none() && enr.is_none() {
                return call.fail(
                    EXIT_UNAVAILABLE,
                    "fetch_failed",
                    "Could not retrieve Reddit post metadata",
                    Object::new(),
                );
            }
            let imgs = enr.as_ref().map(|e| e.image_urls.as_slice()).unwrap_or(&[]);
            let (slots, s, f) =
                download_and_save_images(call, &agent, imgs, MAX_POST_IMAGES, save_images, preview);
            saved_images = s;
            failed_images = f;
            let embeds: Vec<String> = slots.into_iter().flatten().collect();
            let bq = render_reddit_offline_blockquote(
                &target.canonical_url,
                target.community.as_deref(),
                parsed_bq.as_ref(),
                enr.as_ref(),
            );
            inline_md = append_saved_images(&bq, &embeds);
            title = parsed_bq
                .as_ref()
                .and_then(|p| p.title.clone())
                .or_else(|| enr.as_ref().and_then(|e| e.title.clone()))
                .unwrap_or_else(|| "Reddit post".to_owned());
        }
        OfflineArchiveKind::YouTube | OfflineArchiveKind::Media => {
            let (_, bytes) = match fetch_step(&agent, &plan.primary) {
                Ok(v) => v,
                Err(msg) => {
                    return call.fail(EXIT_UNAVAILABLE, "fetch_failed", &msg, Object::new());
                }
            };
            let Some(oembed) = parse_oembed_payload(&bytes) else {
                return call.fail(
                    EXIT_UNAVAILABLE,
                    "no_metadata",
                    "Could not parse media metadata",
                    Object::new(),
                );
            };
            let thumbs: Vec<String> = oembed.thumbnail_url.into_iter().collect();
            let (slots, s, f) =
                download_and_save_images(call, &agent, &thumbs, 1, save_images, preview);
            saved_images = s;
            failed_images = f;
            let embeds: Vec<String> = slots.into_iter().flatten().collect();
            let primary_md = render_embed_markdown(
                &target.canonical_url,
                oembed.title.as_deref(),
                oembed.author_name.as_deref(),
                oembed.provider_name.as_deref().unwrap_or(&target.provider),
            );
            inline_md = append_saved_images(&primary_md, &embeds);
            title = oembed.title.unwrap_or_else(|| target.provider.clone());
        }
        OfflineArchiveKind::Developer | OfflineArchiveKind::WebPage => {
            let (final_url, bytes) = match fetch_step(&agent, &plan.primary) {
                Ok(v) => v,
                Err(msg) => {
                    return call.fail(EXIT_UNAVAILABLE, "fetch_failed", &msg, Object::new());
                }
            };
            let raw_html = String::from_utf8_lossy(&bytes);
            let page_preview = parse_webpage_preview(&raw_html, &final_url);
            let host = web_url(&final_url)
                .map(|u| u.host().trim_start_matches("www.").to_owned())
                .unwrap_or_else(|| "web".to_owned());
            title = page_preview
                .title
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| host.clone());

            if target.kind == OfflineArchiveKind::Developer {
                let thumbs: Vec<String> = page_preview.image_url.into_iter().collect();
                let (slots, s, f) =
                    download_and_save_images(call, &agent, &thumbs, 1, save_images, preview);
                saved_images = s;
                failed_images = f;
                let embeds: Vec<String> = slots.into_iter().flatten().collect();
                let primary_md = render_embed_markdown(
                    &target.canonical_url,
                    Some(&title),
                    page_preview.site_name.as_deref(),
                    &target.provider,
                );
                inline_md = append_saved_images(&primary_md, &embeds);
            } else {
                let readable = extract_readable_html(&raw_html);
                let base_qurl = Url::parse(&final_url, ParsingMode::Strict);
                let mut pictures = PictureList::new();
                let converted = convert_html(&readable, &base_qurl, &mut pictures, false);
                let pic_urls: Vec<String> = pictures
                    .pictures()
                    .iter()
                    .take(MAX_PAGE_IMAGES)
                    .filter_map(|p| validate_public_preview_url(&p.source).map(|u| u.to_encoded()))
                    .collect();
                let (slots, s, f) = download_and_save_images(
                    call,
                    &agent,
                    &pic_urls,
                    MAX_PAGE_IMAGES,
                    save_images,
                    preview,
                );
                saved_images = s;
                failed_images = f;
                let body_md = replace_picture_tokens(&converted.markdown, &|idx, in_link| {
                    let Some(pic) = pictures.pictures().get(idx) else {
                        return String::new();
                    };
                    if let Some(embed) = slots.get(idx).and_then(|o| o.as_deref()) {
                        return embed.to_owned();
                    }
                    if in_link {
                        format!("[{}]({})", pic.alt, pic.source)
                    } else {
                        format!("![{}]({})", pic.alt, pic.source)
                    }
                });
                let cover = slots.iter().flatten().next().cloned();
                let today = call.ctx.today().to_string();
                let note = render_webpage_archive_note(
                    &final_url,
                    &title,
                    None,
                    page_preview.site_name.as_deref(),
                    None,
                    &today,
                    &body_md,
                );
                full_note_md = Some(note);
                inline_md = render_webpage_inline_summary(
                    &final_url,
                    &title,
                    page_preview.site_name.as_deref(),
                    page_preview.description.as_deref(),
                    None,
                    cover.as_deref(),
                );
            }
        }
    }

    let mut out = Object::new();
    out.insert("kind", target.kind.as_str());
    out.insert("url", target.canonical_url.as_str());
    out.insert("title", title.as_str());
    out.insert("savedImages", i64::try_from(saved_images).unwrap_or(0));
    out.insert("failedImages", i64::try_from(failed_images).unwrap_or(0));
    out.insert("markdown", inline_md.as_str());

    if preview || place_raw == "inline" {
        return call.ok(out, &inline_md);
    }

    let body_to_write = full_note_md.as_deref().unwrap_or(&inline_md);
    let default_folder = clippings_folder_for_language(lang_code(call));
    let folder = folder_override.unwrap_or_else(|| default_folder.to_owned());

    match place_raw.as_str() {
        "journal" => {
            let today = call.ctx.today();
            let path = {
                let Some(nb) = call.nb() else {
                    return call.failed();
                };
                day_note(nb.vault(), today).to_open().to_owned()
            };
            if call.is_encrypted(&path) {
                return call.failed();
            }
            let written = write_append(call, &path, &inline_md);
            if !written {
                return call.failed();
            }
            out.insert("path", path.as_str());
            out.insert("place", "journal");
            call.ok(out, &path)
        }
        "heading" => {
            let page_ref_str = call.str("page");
            let heading = call.str("heading");
            let Some(page_ref) = call.page(&page_ref_str, true) else {
                return call.failed();
            };
            if call.is_encrypted(&page_ref.path) {
                return call.failed();
            }
            let ok = write_heading_append(call, &page_ref.path, &heading, &inline_md);
            if !ok {
                return call.failed();
            }
            out.insert("path", page_ref.path.as_str());
            out.insert("place", "heading");
            call.ok(out, &page_ref.path)
        }
        _ => {
            let host = web_url(&target.canonical_url)
                .map(|u| u.host().trim_start_matches("www.").to_owned())
                .unwrap_or_default();
            let safe_title = sanitize_archive_title(&title, &host);
            let Some(nb) = call.nb() else {
                return call.failed();
            };
            let planned = planned_page(nb.vault(), &safe_title, Some(folder.as_str()));
            if planned.path.is_empty() {
                return call.fail(
                    EXIT_USAGE,
                    "bad_page_path",
                    "Could not compute archive note path",
                    Object::new(),
                );
            }
            let content = new_page_text(nb.vault(), &planned.path, None, body_to_write);
            if !nb
                .vault()
                .write_text(&planned.path, &content, ChangeSource::User)
            {
                let err = nb.vault().error_string().to_owned();
                return call.fail(EXIT_INTERNAL, "io_error", &err, Object::new());
            }
            out.insert("path", planned.path.as_str());
            out.insert("place", "page");
            call.ok(out, &planned.path)
        }
    }
}

fn write_append(call: &mut Call<'_>, path: &str, block: &str) -> bool {
    let Some(nb) = call.nb() else {
        return false;
    };
    let existing = nb.vault().read_text(path).unwrap_or_default();
    let next = append_block(&existing, block);
    nb.vault().write_text(path, &next, ChangeSource::User)
}

fn write_heading_append(call: &mut Call<'_>, path: &str, heading: &str, block: &str) -> bool {
    let Some(nb) = call.nb() else {
        return false;
    };
    let existing = nb.vault().read_text(path).unwrap_or_default();
    match insert_under(&existing, heading, block) {
        Ok((next, _)) => nb.vault().write_text(path, &next, ChangeSource::User),
        Err(err) => {
            call.error = Some(err);
            false
        }
    }
}
