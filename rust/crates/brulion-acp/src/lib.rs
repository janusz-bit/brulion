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
pub use client::{Capabilities, Client, ClientEvent};
pub use codehost::*;
pub use connection::{CLOSED_CODE, Connection, Error, Incoming, LineSink};
pub use devices::*;
pub use hostoffer::*;
pub use models::{MODEL_HEADINGS_FROM, ModelName, ModelRow, model_name, model_rows};
pub use remote::*;
pub use remoteterminal::*;
