//! Downloads for the import from web services (`src/core/cloudimport`, docs/IMPORT.md
//! "OneNote", "Todoist", "CSV and Airtable") — the port of the C++ module as a pure crate
//! (docs/RUST.md "Before the bridge"). GUI-free; HTTP only through the host's
//! [`brulion_sync::http::HttpTransport`] ([`CloudHost`]: the network, a timer for the pauses, the clock),
//! single-threaded (`Rc`, `RefCell`: the callbacks are not `Send`, R7). What a download gets
//! becomes input files for the io module's importers, in the shapes they read from disk.
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`apiclient`] | `apiclient.h` | [`ApiClient`]: one service's requests — the token as a Bearer header to the hosts allowed for it (https only), retries after 429 / 503 / 504 and dropped connections with Retry-After ([`retry_delay_seconds`]), a body size limit; [`is_https_host`], [`is_https_domain`] |
//! | [`download`] | `downloads.h` | [`Download`] (progress, finished(files, warnings), failed(code, message); [`FileBudget`]: per file, total, count) |
//! | [`onenote`] | `OneNoteDownload` | Microsoft Graph (a token of the mstodo module's `DeviceCodeLogin` with scope Notes.Read): [`OneNoteDownload::list_notebooks`], [`OneNoteDownload::start`] → `OneNote/onenote.json` + `pages/*.html` + `resources/*` |
//! | [`todoist`] | `TodoistDownload` | the Sync API with a personal token, then the archived projects, the completed tasks (cursor pages, 12-week windows back to the account's join date) and the completed tasks' comments (cursor pages per task); their failure is a warning → `todoist.json` + `_attachments/…` (comment files) |
//! | [`airtable`] | `AirtableDownload` | the REST API with a personal access token: [`AirtableDownload::list_bases`], [`AirtableDownload::list_tables`], [`AirtableDownload::start`] → `airtable.json` + `_attachments/…` |
//! | [`urlfiles`] | `UrlFilesDownload` | the files of a CSV's attachment cells → `_attachments/…` |
//!
//! # Security
//!
//! Tokens stay in memory (registered with `brulion_log`'s redaction while in use) and are never
//! written, logged or put into a message; each service's requests go only to its own hosts
//! (graph.microsoft.com; api.todoist.com and other *.todoist.com for comment files;
//! api.airtable.com, and *.airtableusercontent.com / dl.airtable.com without the token); the files
//! of CSV cells go to any https server, never with credentials. A page's, a comment's or a
//! record's text is data, never code.
//!
//! # What the host lends (R7)
//!
//! * the network: an [`brulion_sync::http::HttpTransport`] (the app's, or `HostTransport` over
//!   `brulion-host`'s `Http`), which answers from its event loop, never inside `send`;
//! * [`PostAfter`]: a task run after some milliseconds (`QTimer::singleShot` of the retries and of
//!   the spacing between Airtable's requests) and [`NowMs`], the clock a Retry-After date is read
//!   against.
//!
//! The signals of the C++ `QObject`s are listeners (`on_progress`, `on_finished`, `on_failed`,
//! `on_notebooks_listed`, …); none runs after [`Download::cancel`] or once the download is dropped.
//!
//! # Differences from the C++ (each pinned by a test)
//!
//! * [`attachment_input_path`] is a copy of brulion-io's part B (`csv_attachment_input_path`):
//!   part A has not got it yet; the test pins the C++'s hash.
//! * `QMimeDatabase`'s preferred suffix of a MIME type is a table of the common types
//!   (`image/jpeg` → ".jpg"); any other type has no suffix.
//! * Airtable's attachment fields are walked in the order the schema lists them (the C++ walks a
//!   `QSet`).
//! * A Retry-After date is read by [`retry_delay_seconds`]'s own reader of `ddd, dd MMM yyyy
//!   HH:mm:ss` (the day's name is not checked against the date).
//! * `tr("%n MB")` is the text with `%n` filled in here: the plural forms of a catalog are not
//!   chosen.
//! * The importers of OneNote, Todoist and Airtable are part B of brulion-io: the tests check the
//!   files a download gives (their paths and contents), not what an importer makes of them.

#![forbid(unsafe_code)]

pub mod airtable;
pub mod apiclient;
pub mod download;
pub mod onenote;
pub mod todoist;
pub mod urlfiles;

pub use airtable::{AirtableBase, AirtableDownload, AirtableTable};
pub use apiclient::{
    ApiClient, ApiLimits, ApiRequest, CloudHost, Done, HostFn, NowMs, PostAfter, is_https_domain,
    is_https_host, retry_delay_seconds,
};
pub use download::{Download, FailedFn, FileBudget, FinishedFn, ProgressFn, attachment_input_path};
pub use onenote::{OneNoteDownload, OneNoteNotebook};
pub use todoist::TodoistDownload;
pub use urlfiles::UrlFilesDownload;
