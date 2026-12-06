//! Microsoft To Do — the port of the C++ core module `mstodo` (`src/core/mstodo`): the Microsoft To
//! Do download for the import (docs/IMPORT.md "Microsoft To Do"): the OAuth device-code sign-in at
//! the Microsoft identity platform (v2 endpoint, public client: the user's own app registration,
//! no secret) and the download of every list with its tasks, steps, links and attachments from
//! Microsoft Graph into the JSON bundle the io module's "mstodo" importer reads. The access token
//! lives in memory for one import; nothing is stored, no refresh token is asked for.
//!
//! UI-free, no I/O of its own, no async runtime, no thread (R7): both are state machines the host
//! drives. They queue the requests they want sent and send them over the host's
//! [`brulion_host::Http`] when the host calls `pump` (after `start`, after each callback of the
//! `Http` it ran, after a timer fired); the waits (the sign-in's polling interval, Retry-After)
//! are [`Timer`]s the host starts and answers with `timer_fired`; what the C++ emits as signals
//! is taken as events.
//!
//! | Module | C++ files | Holds |
//! |---|---|---|
//! | [`auth`] | `deviceauth.h`, `deviceauth.cpp` | [`validate_client_id`], [`validate_authority`], [`describe_auth_error`], [`DeviceCodeLogin`] |
//! | [`download`] | `download.h`, `download.cpp` | [`TodoDownload`], [`DownloadLimits`] |
//!
//! `messages_p.h`'s `MsTodoMessages::tr` is [`brulion_tr::tr!`] in the same context (the
//! catalogs' translations stay).
//!
//! # Differences from the C++
//!
//! * No `QObject`: no signals (events), no `QTimer` (timers given to the host), no `QPointer` (a
//!   cancelled machine forgets its requests and timers: an answer or a timer of an earlier run
//!   finds nothing).
//! * Time: the code's life is measured on the host's [`brulion_host::Clock`] (monotonic); the
//!   bundle's "exported" is its UTC time.
//! * A request with no answer ([`brulion_host::HttpError`]) is the C++'s status 0; `Timeout` is its
//!   `timedOut`.
//! * The io module's importer is not ported yet: the test that feeds the bundle to it checks the
//!   bundle itself.

#![forbid(unsafe_code)]

pub mod auth;
pub mod download;
mod wire;

pub use auth::*;
pub use download::*;
pub use wire::Timer;
