//! The Web Clipper's side in Brulion (`src/core/clipper`, docs/CLIPPER.md): what the browser
//! extension (`clipper/` at the repository's top) sends, read and checked, and turned into
//! Markdown for a page, today's journal or a heading's section — the port of the C++ module as a
//! pure crate (docs/RUST.md "Before the bridge"; the C++ stays the source of truth until its
//! facade replaces it).
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`nativemessaging`] | `nativemessaging.h` | [`FrameDecoder`] (`feed` bytes, `next_frame`: a JSON object or a [`FrameError`] — `TooLarge` ends the stream, `Truncated` at the end), [`encode_frame`], the limits [`MAX_INCOMING_BYTES`] (64 MiB) / [`MAX_OUTGOING_BYTES`] (1 MiB) |
//! | [`request`] | `request.h` | [`ClipRequest`] (kind, url, title, html, selection, metadata, screenshot, picture / link, tags, [`ClipPlace`] {page, journal, heading}, [`TemplateChoice`], download of pictures, vault), [`parse_clip_request`] (sizes bounded, paths with "..", hidden or absolute parts refused), [`clean_line`], [`checked_folder`], [`checked_page_path`], [`clean_tags`], [`tag_text`], [`checked_link_url`] |
//! | [`cliptemplate`] | `cliptemplate.h` | [`builtin_templates`] (brulion, obsidian, joplin, link), [`fill_clip_template`] ([`ClipValues`] and the variables of every template; YAML-safe frontmatter, `key::` lines, Markdown text), [`frontmatter_as_block_properties`], [`parse_published`], [`as_quote`] |
//! | [`article`] | `article.h` | [`convert_html`] (HTML → Markdown with picture tokens, relative addresses resolved, links kept to http(s) / mailto: / the page), [`PictureList`], [`replace_picture_tokens`], [`resolve_web_url`] |
//! | [`pictures`] | `pictures.h` | [`PictureBatch`] (the download within [`PictureLimits`]; a result per picture), [`decode_data_picture`], [`picture_file_name`] |
//! | [`nativehost`] | `nativehost.h` | [`host_name`], the extension ids, [`host_manifest`], [`host_location`] per [`Browser`] / [`Os`] / [`Scope`], [`is_native_messaging_launch`] |
//! | [`hostinstall`] | `hostinstall.h` | [`host_state`] / [`install_host`] / [`uninstall_host`] (files; Windows' registry lent as a [`Registry`]), [`current_environment`], [`default_host_program`], [`is_nix_os`] |
//!
//! # What the host lends (R7)
//!
//! * The network of [`PictureBatch`] is `brulion_webpicture::PictureHttp`: the host starts and
//!   aborts requests when the batch asks and reports what its network says
//!   ([`PictureBatch::on_finished`], [`PictureBatch::on_redirected`] …); the whole download's
//!   deadline is the host's timer ([`PictureBatch::deadline_ms`], [`PictureBatch::on_deadline`]);
//!   what the C++ posts to its event loop is [`PictureBatch::run_posted`].
//! * The registry of Windows is a [`Registry`]; files are `std::fs` (the manifests' folder is the
//!   caller's to name).
//!
//! # Differences from the C++ (each pinned by a test)
//!
//! * Text is UTF-8; the limits the C++ counts in UTF-16 units are counted in them
//!   (`brulion_util::strings::utf16_len`). A lone surrogate cannot be in a Rust string: the
//!   C++'s `withoutControls` drops one, here it is a U+FFFD the facade made before.
//! * `QUrl` is `brulion_qurl::Url` (it gained `resolved` and `is_relative` for [`article`]);
//!   `QDateTime::fromString(…, Qt::RFC2822Date)` is `brulion_qt::date_time_from_rfc2822`, written
//!   from the grammar (Qt's source is not at hand); [`parse_published`] returns the wall-clock
//!   time as the page wrote it, a `jiff::civil::DateTime` (a time inside a daylight-saving gap
//!   stays as written, the C++ moves it on).
//! * [`default_host_program_in`] takes the environment as arguments (the tests cannot change the
//!   process's), [`host_state`] and its siblings take the [`Registry`].
//! * `QFileInfo::isExecutable` is "any execute bit" on Unix (no check of the user's groups).
//! * [`BuiltinTemplate::name`] is the English text; the catalogs' context stays `brulion::clipper`.
//!
//! The browser extension's own test (`tests/core/clipper/extension-test.sh`, ctest
//! `tst_clipper_extension`) runs the extension's scripts under Node: it does not test this
//! module, and stays as it is.

#![forbid(unsafe_code)]

pub mod article;
pub mod cliptemplate;
pub mod hostinstall;
pub mod nativehost;
pub mod nativemessaging;
pub mod offline;
pub mod pictures;
pub mod request;

pub use article::*;
pub use cliptemplate::*;
pub use hostinstall::*;
pub use nativehost::*;
pub use nativemessaging::*;
pub use offline::*;
pub use pictures::*;
pub use request::*;
