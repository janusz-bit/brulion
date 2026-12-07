//! Publishing — the port of the C++ core module `publish` (`src/core/publish`, docs/UI.md
//! "Publishing", docs/CLI.md `publish`): a page or chosen notes as a website at an address with
//! one command — GitHub Pages, a WebDAV folder of one's own, Nextcloud with a public link
//! (optionally with a password and an expiry date), or a folder on this device, optionally with
//! password-protected pages.
//!
//! UI-free; the network, event loop and clock are lent by the host (`brulion-host`'s `Http` and
//! `Clock`, `brulion-sync`'s `HttpTransport` and `Post`, R7); single-threaded (the thread that
//! owns the objects) except [`build_site`] and [`protect_site`], which are pure; persisted JSON
//! formats byte for byte (`brulion-qtjson`, R8).
//!
//! | Module | C++ header | Holds |
//! |---|---|---|
//! | [`selection`] | `selection.h` | [`PublishItem`], [`ItemKind`], [`PublishScope`], [`LeftOutReason`], [`LeftOut`], [`PublishSelection`], [`select_files`], [`publish_flag`], [`strip_encrypted`], [`is_encrypted_file`], [`is_hidden_path`], [`is_extension_page`] |
//! | [`target`] | `target.h` | [`PublishTarget`], [`TargetKind`], [`SiteContent`], [`PublishStatus`], JSON, [`check_target`], [`identity`], [`describe`], [`dav_url`], [`pages_path`], [`default_pages_url`], [`site_address`], [`new_target_id`], [`ensure_protect_salt`] |
//! | [`site`] | `site.h` | [`SiteFile`], [`SiteInput`], [`SiteBuild`], [`build_site`], [`PreparedSite`], [`prepare_site`], [`site_input_for`], [`files_to_read`] |
//! | [`protect`] | `protect.h` | [`SiteProtection`], [`LockTexts`], [`ProtectedSite`], [`lock_texts`], [`protect_site`]: AES-256-GCM + PBKDF2-HMAC-SHA256 sites opened in the browser with WebCrypto |
//! | [`manifest`] | `manifest.h` | [`ManifestFile`], [`PublishManifest`], [`manifest_to_json`], [`manifest_from_json`] |
//! | [`plan`] | `plan.h` | [`FileAction`], [`PlannedFile`], [`RemoteFile`], [`RemoteState`], [`VersionKind`], [`PublishPlan`], [`plan_publish`], [`plan_unpublish`] |
//! | [`publisher`] | `publisher.h` | [`Publisher`], [`PublishCredentials`], [`FileFailure`], [`PublishReport`], [`ProgressFn`], [`ReportFn`]: preview, publish, unpublish and cancel over GitHub Pages, WebDAV, Nextcloud and a folder on this device |
//! | [`ocs`] | `ocs.h` | [`OcsShareClient`], [`Share`], [`OcsError`], [`share_path`]: Nextcloud's OCS Share API public links |
//! | [`store`] | `store.h` | [`PublishStore`], [`secret_file`], [`github_token_file`], [`write_secret`], [`read_secret`] |
//! | [`messages`] | `messages.h` | [`error_text`], [`warning_text`], [`reason_text`], [`action_text`], [`kind_text`], [`published_footer`] (`tr!` in context `PublishMessages`) |
//!
//! # Privacy
//!
//! A published page shows only published pages — its links to others are plain text, its backlinks
//! and tag pages list published pages only, its queries and charts count published pages only;
//! hidden folders, conflict copies, encrypted pages, files and fragments are never published;
//! `publish: false` pages never, extension pages, conversations with AI and templates only when
//! chosen; macros of extensions stay as written (they are computed over the whole notebook).
//! Tokens and passwords are registered with `brulion-log` and masked in error messages.
//!
//! # Differences from the C++ (known, deliberate)
//!
//! * **No Qt, no async runtime (R7).** [`Publisher`] takes the host's [`brulion_host::Http`] (or
//!   an [`brulion_sync::http::HttpTransport`] via [`Publisher::with_transport`]), event-loop
//!   [`brulion_sync::Post`] and [`brulion_host::Clock`]; `progress` is a listener
//!   ([`Publisher::on_progress`]) rather than a Qt signal; log lines (`qCInfo`/`qCDebug`/
//!   `qCWarning`) are not written yet.
//! * **Full `VaultConfig` parameter.** `brulion-index`'s `VaultIndex::config()` holds only the
//!   Markdown dialect's fields, so [`select_files`] and [`prepare_site`] take
//!   [`brulion_vault::config::VaultConfig`] alongside the index for `templates_folder`.
//! * **Times and dates.** Timestamps in targets and manifests are [`brulion_qt::IsoDateTime`]
//!   (written in `Qt::ISODate` without milliseconds, matching Qt); expiry dates are
//!   `Option<jiff::civil::Date>`; `SiteInput::now` is `Option<jiff::civil::DateTime>`.
//! * **MIME types of sealed files.** [`protect_site`] uses `brulion-io`'s extension table
//!   (`mime_for_path`) instead of `QMimeDatabase`: common formats match (`image/png`,
//!   `application/pdf`, …), rare extensions fall back to `"application/octet-stream"`.
//! * **Paths and separators.** [`describe`] keeps POSIX `/` for folder targets (native separators
//!   are the facade's); [`check_target`] treats paths starting with `/` or `:` as absolute;
//!   [`site_address`] builds `file://` URLs through `brulion-qurl`.
//! * **Atomic writes.** [`PublishStore`], [`write_secret`] and the folder backend write through a
//!   temporary file renamed into place (`std::fs`) instead of `QSaveFile`.
//! * **Texts.** [`messages`] and [`lock_texts`] go through `tr!` in the C++ context
//!   `"PublishMessages"`, so the existing translations in `i18n/` apply without changes; without a
//!   host translator texts stay English.
//! * **Counts and indices.** Counts are `usize` where non-negative; [`SiteProtection::random`] is
//!   an `Option<RandomFn>` (`Arc<Mutex<dyn FnMut(&mut [u8]) + Send>>`).

#![forbid(unsafe_code)]

mod backend;
mod backend_folder;
mod backend_github;
mod backend_webdav;

pub mod manifest;
pub mod messages;
pub mod ocs;
pub mod plan;
pub mod protect;
pub mod publisher;
pub mod selection;
pub mod site;
pub mod store;
pub mod target;

pub use manifest::{ManifestFile, PublishManifest, manifest_from_json, manifest_to_json};
pub use messages::{
    action_text, error_text, kind_text, published_footer, reason_text, warning_text,
};
pub use ocs::{Done, Finished, OcsError, OcsShareClient, Share, share_path};
pub use plan::{
    FileAction, PlannedFile, PublishPlan, RemoteFile, RemoteState, VersionKind, action_name,
    plan_publish, plan_unpublish,
};
pub use protect::{
    LockTexts, PROTECT_FILE_MAGIC, PROTECT_ITERATIONS, PROTECT_SALT_SIZE, ProtectedSite, RandomFn,
    SiteProtection, lock_texts, protect_site,
};
pub use publisher::{
    FileFailure, ProgressFn, PublishCredentials, PublishReport, Publisher, ReportFn,
};
pub use selection::{
    ItemKind, LeftOut, LeftOutReason, PublishItem, PublishScope, PublishSelection, StrippedText,
    VaultPath, is_encrypted_file, is_extension_page, is_hidden_path, item_kind_from_name,
    item_kind_name, publish_flag, reason_name, select_files, strip_encrypted,
};
pub use site::{
    PreparedSite, ReadFile, SiteBuild, SiteFile, SiteInput, build_site, files_to_read,
    prepare_site, site_input_for,
};
pub use store::{PublishStore, github_token_file, read_secret, secret_file, write_secret};
pub use target::{
    PublishStatus, PublishTarget, SiteContent, TargetKind, check_target, content_from_name,
    content_name, dav_url, default_pages_url, describe, ensure_protect_salt, identity,
    kind_from_name, kind_name, local_time, new_target_id, pages_path, site_address,
    site_address_of, status_from_json, status_to_json, target_from_json, target_to_json,
};
