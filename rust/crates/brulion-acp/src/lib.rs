//! The Agent Client Protocol from the client's side and the relay to agents on other computers
//! (`src/core/acp`).
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`acp`] | `acp.h` / `acp.cpp` | blocks, options, [`TurnState`], [`SessionInfo`], questions, tool input in words |
//! | [`connection`] | `acp.h` (`Connection`) | JSON-RPC 2.0 over lines, requests kept with a tag |
//! | [`models`] | `models.h` | [`model_name`], [`model_rows`]: the model picker's rows |
//! | [`remote`] | `remote.h` | the host's API over HTTP: pairing, info, turns, [`RemoteStream`] |
//! | [`codehost`] | `codehost.h` | Code mode's projects, worktrees, changes and git on another computer |
//! | [`hostoffer`] | `hostoffer.h` | the agents a computer offers in the notebook's config.json |
//! | [`apptunnel`] | `apptunnel.h` | the app's live tools for an agent on another computer: `_meta`, calls, answers |
//! | [`remoteterminal`] | `remoteterminal.h` | a terminal of a project's thread on another computer: [`RemoteTerminal`], the host's [`TerminalBacklog`] |
//! | [`appchats`] | `appchats.h` | the conversations the desktop app runs, followed and steered from another device |
//! | [`devices`] | `devices.h` | the user's devices and their threads: scopes, connection, publication, inbox |
//! | [`client`] | `acp.h` (`Client`) | [`Client`]: the handshake, sessions, turns; signals as [`ClientEvent`]s |
//!
//! Everything is pure (R7): the protocol over a `send` function and the bytes the agent wrote
//! (tests play the agent), HTTP through `brulion_host::Http`, time through `brulion_host::Clock`;
//! the agent's own process (`QProcess`) stays the app's (`src/app/shell/workspaceagents.h`), so no
//! `Spawner` is used. The C++ stays the source of truth until the facade replaces it.
//!
//! One thread: the host calls every `Http` callback on its main thread (R7), where the streams and
//! the terminal live, so [`HttpHandle`] is an `Rc<dyn Http>`, a stream's and a terminal's state a
//! `RefCell` behind an `Rc`, and the callbacks of the requests ([`Done`], [`DoneError`], …) are not
//! `Send`. A [`ClockHandle`] stays an `Arc` (a clock is shared state of its own).
//!
//! # Known differences from the C++ (each pinned by `tests/differences.rs` or the test of its row)
//!
//! * Qt's signals are events: [`Client::take_events`] ([`ClientEvent`]), [`RemoteStream::take_events`]
//!   ([`StreamEvent`]), [`RemoteTerminal::take_events`] ([`TerminalEvent`]), in the order they
//!   happened; the C++ slots that answered inside a signal (`setHandler`, `setExtensionHandler`) are
//!   flags ([`Client::set_handler`], [`Client::set_extension_handler`]) and their requests events
//!   ([`ClientEvent::Request`], [`ClientEvent::ExtensionRequest`]) the app answers with
//!   [`Client::respond`]. A consumer that stops a stream or a terminal while it takes the events of an
//!   answer finds the next poll already on its way (its answer is dropped).
//! * `QTimer`s are state the host drives: [`RemoteStream::run_timers`] / [`RemoteStream::next_timer_ms`]
//!   (the batching of the lines written in one go, the retries after a failure), the same for
//!   [`RemoteTerminal`]; time is the host's [`brulion_host::Clock`].
//!   [`Client`]'s look at the turns of the agent's own ([`ClientEvent::OwnTurnStarted`]) is one too
//!   ([`Client::run_timers`] / [`Client::next_timer_ms`]), and its clock is lent with
//!   [`Client::set_clock`]; without one time stands still (a stopped turn's quiet time never ends,
//!   an own turn that says nothing of its end never times out).
//! * A request's callback is a tag ([`Connection`]): [`Connection::receive`] and
//!   [`Connection::close`] hand back what happened. Requests waiting when a connection closes fail in
//!   the order of their ids; options a turn asks for are set in the order of their ids; the sessions
//!   are listed in the order of their keys (the C++'s `QHash`es have none).
//! * A request's address is the encoded text of its `QUrl` (`HttpRequest::url`), and there is no
//!   limit of the answer's size to set (`HttpRequest::maxBodyBytes`); a request that was cancelled is
//!   "no answer".
//! * A device's time is milliseconds since the epoch; a text without a zone is read as UTC (the C++
//!   converts it from local time: this crate reads no system zone).
//! * `QDir::isAbsolutePath` is "starts with `/`" (no `:/` resources); `QDir::home()` is `$HOME`;
//!   `QChar::isPrint` is by the general categories of the crate's Unicode tables.
//! * Lone surrogates cannot reach Rust: a cut inside a pair drops the half (as `brulion-qt` does).
//! * [`remote_git`] answers a request it refuses inside the call (as the C++ does; every other
//!   callback comes later).
//!
//! # Tests
//!
//! Every test function of `tests/core/acp` is ported with its rows (the test files are named as the
//! C++ ones), a few adapted where a signal handler acted inside the signal (`receiverDeletesTheStream`,
//! the "stopped by whoever took the bytes" part of `clientEdges`); `tests/props.rs` has the property
//! tests (readers never panic and keep their bounds, lines read the same however cut).
#![forbid(unsafe_code)]

pub mod acp;
pub mod appchats;
pub mod apptunnel;
pub mod client;
pub mod codehost;
pub mod connection;
pub mod devices;
pub mod hostoffer;
pub mod isotime;
mod json;
pub mod models;
pub mod remote;
pub mod remoteterminal;
mod text;

pub use acp::*;
pub use appchats::*;
pub use apptunnel::*;
pub use client::{Capabilities, Client, ClientEvent, DEFAULT_OWN_TURN_QUIET_MS};
pub use codehost::*;
pub use connection::{CLOSED_CODE, Connection, Error, Incoming, LineSink};
pub use devices::*;
pub use hostoffer::*;
pub use models::{MODEL_HEADINGS_FROM, ModelName, ModelRow, model_name, model_rows};
pub use remote::*;
pub use remoteterminal::*;
