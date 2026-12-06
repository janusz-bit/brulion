//! GitHub — the port of the C++ core module `github` (`src/core/github`): a notebook kept in a
//! GitHub, GitLab or Forgejo repository through their REST APIs. UI-free; the network is the
//! host's ([`brulion_host::Http`]), the files the vault's, the event loop and clocks the host's
//! too (R7); one thread. State in the vault's `LocalStore` byte for byte as the C++ writes it
//! (R8).
//!
//! | Module | C++ files | Holds |
//! |---|---|---|
//! | [`address`] | `address.h`, `address.cpp` | [`parse_repo_address`], [`split_ref_path`], [`normalize_folder`], the validators, [`web_url`], [`commit_url`], [`file_url`], [`new_token_url`], [`encode_path`] |
//! | [`gitobjects`] | `gitobjects.h`, `gitobjects.cpp` | [`blob_sha`], [`is_sha`], [`short_sha`], [`is_lfs_pointer`], the file modes |
//! | [`client`] | `client.h`, `client.cpp` | [`RepoHost`] (what RepoSync asks of a Git host), [`GitHubClient`], [`GitHubError`] and its codes, the API's value types |
//! | [`transport`] | `sync::HttpTransport` | [`Reply`]: a finished request over the host's `Http` |
//! | [`resthost`] | `resthost.h`, `resthost.cpp` | [`RestHost`]: what Forgejo's and GitLab's clients share |
//! | [`forgejo`] | `forgejo.h`, `forgejo.cpp` | [`ForgejoClient`] (Forgejo, Gitea, Codeberg) |
//! | [`gitlab`] | `gitlab.h`, `gitlab.cpp` | [`GitLabClient`] |
//! | [`hostaddress`] | `hostaddress.h`, `hostaddress.cpp` | [`parse_hosted_address`], [`detect_host`], [`host_web_url`], [`host_commit_url`], [`host_token_url`], [`make_host`] |
//! | [`reposync`] | `reposync.h`, `reposync.cpp`, `reposync_p.h` | [`RepoSync`]: pull, history, bookkeeping, local changes |
//! | [`reposync_commit`] | `reposync_commit.cpp` | commit and propose |
//!
//! # Differences from the C++
//!
//! * A `QObject` with signals is a plain struct: [`RepoSync`] has listeners
//!   ([`RepoSync::on_progress`], [`RepoSync::on_state_changed`]) and is told of the vault's
//!   changes by [`RepoSync::on_vault_changed`] (`Vault::changed`); its clock, event loop, delayed
//!   tasks and monotonic clock come as a [`RepoSyncEnv`], `QTimer::singleShot` is the host's.
//! * The clients answer through [`brulion_host::Http`], whose callbacks run on the host's main
//!   thread and are not `Send` (the clients share `Rc`s, as brulion-sync's do). The handlers wait
//!   in a table of that thread and the callback given to the host holds the call's number only
//!   (`transport`): a client that is dropped takes its handlers out and answers nothing, as a
//!   destroyed `QObject`.
//! * [`Reply`] is `sync::HttpResponse` (a failed request's [`brulion_host::HttpError`] is status 0,
//!   a cancelled call status −1).
//! * URLs are [`brulion_qurl::Url`]s (`QUrl`); request URLs are their `to_encoded()`.
//! * [`FileCommit::when_ms`] is ms since the epoch (`QDateTime`), a date without a zone read as
//!   UTC (the C++ reads it in the system's zone).
//! * The log lines (`qCDebug`, `qCInfo`, `qCWarning` of the sync and net categories) are not
//!   written.
//! * [`ForgejoClient::create`] and [`GitLabClient::create`] make a [`RestHost`] (the C++ subclasses).
//! * [`RepoSync::refresh_proposal`]'s callback takes the error and the proposal.
//! * Sizes and counts in reports are `i32`/`i64` as the C++'s ints and `qint64`s; a pull's unchanged
//!   folder is listed from the bookkeeping sorted by path (the C++: `QHash`'s order).
#![forbid(unsafe_code)]

pub mod address;
pub mod client;
pub mod forgejo;
pub mod gitlab;
pub mod gitobjects;
pub mod hostaddress;
pub mod reposync;
mod reposync_commit;
pub mod resthost;
pub mod transport;

pub use address::*;
pub use client::*;
pub use forgejo::ForgejoClient;
pub use gitlab::GitLabClient;
pub use gitobjects::*;
pub use hostaddress::*;
pub use reposync::*;
pub use resthost::RestHost;
pub use transport::Reply;
