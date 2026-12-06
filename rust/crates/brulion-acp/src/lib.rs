//! The Agent Client Protocol from the client's side and the relay to agents on other computers
//! (`src/core/acp`).
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`acp`] | `acp.h` / `acp.cpp` | blocks, options, [`TurnState`], [`SessionInfo`], questions, tool input in words |
//! | [`connection`] | `acp.h` (`Connection`) | JSON-RPC 2.0 over lines, requests kept with a tag |
//! | [`client`] | `acp.h` (`Client`) | [`Client`]: the handshake, sessions, turns; signals as [`ClientEvent`]s |

#![forbid(unsafe_code)]

pub mod acp;
pub mod client;
pub mod connection;
mod json;
mod text;

pub use acp::*;
pub use client::{Capabilities, Client, ClientEvent};
pub use connection::{CLOSED_CODE, Connection, Error, Incoming, LineSink};
