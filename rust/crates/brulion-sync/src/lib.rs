//! Sync — the port of the C++ core module `sync` (`src/core/sync`): Nextcloud/WebDAV sync's
//! pure parts. UI-free, no I/O of its own (R7), any thread; persisted formats byte for byte (R8).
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
pub mod synctypes;
pub mod url;
pub mod webdavclient;

pub use cardmerge::*;
pub use conflicts::*;
pub use davxml::*;
pub use diff::*;
pub use errors::*;
pub use merge::*;
pub use remote::*;
pub use scheduler::*;
pub use syncengine::*;
pub use synchistory::*;
pub use synctypes::*;
pub use url::*;
pub use webdavclient::*;
