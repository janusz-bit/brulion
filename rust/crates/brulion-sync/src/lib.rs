//! Sync — the port of the C++ core module `sync` (`src/core/sync`): Nextcloud/WebDAV sync (the
//! pure parts, the engine, the WebDAV client over an HTTP seam, the folder transport, the
//! Syncthing helpers). UI-free; the network, processes, timers and clocks are the host's (R7:
//! callbacks the host posts, never inside the call), single-threaded like the C++; persisted
//! formats byte for byte (R8). `sync.h`'s overview is this table.
//!
//! | Module | C++ header | Holds |
//! |---|---|---|
//! | [`diff`] | `diff.h` | [`diff_lines`], [`diff_comm`], [`diff3_regions`]: Myers' line diff with a work budget |
//! | [`merge`] | `merge.h` | [`merge3`] (three-way merge of notes), [`union_lines`], [`split_text`], [`join_lines`], [`merge_json3`], [`merge_word_set3`] |
//! | [`cardmerge`] | `cardmerge.h` | [`merge_card_state`]: flashcards' scheduling state in a merge |
//! | [`conflicts`] | `conflicts.h` | conflict copies' names: [`conflict_copy_path`], [`parse_brulion_conflict`], [`find_conflicts`] |
//! | [`errors`] | `errors.h` | [`WebDavError`], [`SyncError`] and their codes' names |
//! | [`url`] | `url.h` | [`encode_path`], [`decode_segment`], [`nextcloud_dav_url`], [`url_pathname`], [`href_pathname`], [`relative_to`], [`join_url`], [`normalize_etag`], [`basic_auth`] |
//! | [`davxml`] | `davxml.h` | [`parse_multistatus`] (on `brulion-qxml`), [`write_multistatus`], [`propfind_body`], [`parse_http_date`], [`http_date`], [`parse_status_line`] |
//! | [`synchistory`] | `synchistory.h` | [`SyncRunRecord`] (its JSON byte for byte), [`SyncHistory`], [`SyncOutcome`], [`outcome_of`], [`needs_user`] |
//! | [`encryption`] | `encryption.h` | [`encryption::Keys`], names (AES-SIV, base32), sizes, [`encryption::Encryptor`] / [`encryption::Decryptor`] (64 KiB GCM chunks), [`encryption::seal`], [`encryption::open`] |
//! | [`encryptionkeys`] | `encryptionkeys.h` | the key file `.brulion/encryption.json`: [`encryptionkeys::create_key_file`], unlocking, changing the password, recovery keys |
//! | [`encryptingtransport`] | `encryptingtransport.h` | the layer's framing: [`encryptingtransport::EncryptedFolder`] (request URLs, Destination, listings, bodies), [`encryptingtransport::StreamedDownload`] |
//! | [`synctypes`] | `synctypes.h` | [`RemoteEntry`], [`SyncFileState`] (its JSON), [`SyncReport`], actions, triggers, phases |
//! | [`syncengine`], [`syncrun`], [`syncfolders`], [`pool`], [`scheduler`] | `syncengine.h`, `syncrun.cpp`, `syncfolders.cpp`, `pool_p.h`, `scheduler.h` | the engine over [`Remote`] and the scheduler over the host's timers (part 2) |
//! | [`http`] | `http.h`, `util_p.h` | the HTTP seam: [`http::HttpTransport`], [`http::TransportRequest`] / [`http::TransportResponse`], [`http::HttpAbort`], [`http::is_same_server`], and [`http::HostTransport`], the seam over `brulion-host`'s `Http` |
//! | [`request`] | `request_p.h` | [`request::send_request`]: a request's callback runs once, from the loop, the answer's size limit holds |
//! | [`webdavclient`] | `webdavclient.h` | [`WebDavClient`] implementing [`Remote`]: list, stat, get into a sink, put, put from a source read as it is sent, delete, move, mkdirs, listing of one folder, versions, the connection test, instrumentation |
//! | [`folderstorage`], [`foldertransport`] | `folderstorage.h`, `foldertransport.h` | [`FolderStorage`], [`LocalFolderStorage`] (`std::fs`), and [`FolderDavTransport`]: a folder of the device answering a WebDAV client |
//! | [`syncthing`] | `syncthing.h` | [`SyncthingClient`] over the seam, `find_folder_for_path`, `normalize_fs_path`, `guess_home`, [`stignore_template`] |
//! | [`encryptingtransport`] | `encryptingtransport.h` | also [`encryptingtransport::EncryptingTransport`]: the layer as an [`http::HttpTransport`] around the host's |
//!
//! # Differences from the C++
//!
//! * Line indexes and offsets are `usize` (R5: byte offsets in UTF-8 text).
//! * [`cardmerge`]: a review time written without a zone is read as UTC; the C++ reads it in the
//!   system's zone (`QDateTime::toUTC()` of a local time). Times with "Z" or an offset (what the
//!   Spaced Repetition plugin and Logseq write) compare the same.
//! * [`conflicts::conflict_stamp`] takes the local wall-clock time; the C++ converts a
//!   `QDateTime` with `toLocalTime()`.
//! * [`davxml::parse_multistatus`]'s error text names the XML error's kind, not Qt's message.
//! * Part 3 — the time limit of a request is the transport's (`timeout_ms` of the request: the host
//!   enforces it); the C++ also armed a `QTimer` of its own in `sendRequest`, and its
//!   `NetworkHttpTransport` (Qt's network stack: redirects only to the same server, proxies,
//!   certificates, the body limit while the body arrives) is the host's, as are the folder
//!   transport's worker thread (Android's blocking document providers) and `QLockFile`.
//! * The WebDAV client reads a [`remote::UploadSource`]'s bytes without knowing their size
//!   beforehand: a source of another size fails the upload as Cancelled with "changed its size"
//!   (the C++ read the device's `size()`), before the server sees a request where the transport
//!   does not stream, and when the transport reads the last byte where it does.
//! * The clients report through sinks ([`webdavclient::NetLogSink`], [`SyncthingLogSink`]) and take
//!   a monotonic clock in ms: no `QLoggingCategory`, no `QElapsedTimer`.
//! * `brulion-host`'s `HttpCallback` is no longer `Send` (the core's state lives on the host's
//!   main thread), and `brulion-qurl` gained `Url::to_string_removing` (`QUrl::toString` with
//!   `RemoveUserInfo`, `RemoveQuery` and `RemoveFragment`).
//! * [`encryptingtransport::EncryptingTransport`] hands pieces of at most the transport's size
//!   ([`http::STREAM_PIECE_BYTES`], 256 KiB, `HttpRequest::StreamPieceBytes`) to a sink, where the
//!   framing's own [`encryptingtransport::STREAM_PIECE_BYTES`] (part 1) is 64 KiB: a sink sees
//!   either, both are "at most".
//! * Times of reports and the history are [`brulion_qt::IsoDateTime`]s (the wall clock as
//!   written, its zone if any); [`SyncHistory`] owns its `LocalStore` and has no signal:
//!   [`SyncHistory::clear`] says whether anything changed.
//!
//! # Where it matches Qt on purpose
//!
//! * `QRegularExpression` sets no UCP: `\d`, `\s` and `\b` are ASCII's in conflict names, status
//!   lines and HTTP dates (the oracle found it).
//! * JSON is `brulion-qtjson`'s (`QJsonDocument`), XML `brulion-qxml`'s (`QXmlStreamReader`),
//!   URLs `brulion-qurl`'s (`QUrl`), ISO dates `brulion-qt`'s.
//!
//! The differential test (`tests/qt_oracle.rs`, `tests/oracle/`) answers 14 192 generated records
//! as the C++ module answers them.
#![forbid(unsafe_code)]

pub mod cardmerge;
pub mod conflicts;
pub mod davxml;
pub mod diff;
pub mod encryptingtransport;
pub mod encryption;
pub mod encryptionkeys;
pub mod errors;
pub mod folderstorage;
pub mod foldertransport;
pub mod http;
pub mod merge;
pub mod pool;
pub mod remote;
pub mod request;
pub mod scheduler;
pub mod syncengine;
pub mod syncfolders;
pub mod synchistory;
pub mod syncrun;
pub mod syncthing;
pub mod synctypes;
pub mod url;
pub mod webdavclient;

pub use cardmerge::*;
pub use conflicts::*;
pub use davxml::*;
pub use diff::*;
pub use errors::*;
pub use folderstorage::*;
pub use foldertransport::{
    DEVICE_FOLDER_SCHEME, FolderDavTransport, device_folder_id, device_folder_url,
    is_device_folder_url,
};
pub use merge::*;
pub use remote::*;
pub use scheduler::*;
pub use syncengine::*;
pub use synchistory::*;
pub use syncthing::*;
pub use synctypes::*;
pub use url::*;
pub use webdavclient::*;
