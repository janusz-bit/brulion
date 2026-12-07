//! Pure-Rust server, daemon, OAuth 2.1, webhook, host-sync, and ACP remote-host subsystems of
//! `brulion-cli` (`src/cli/`).
//!
//! Every module keeps I/O, sockets, PTYs, child processes, clocks, and file systems behind narrow
//! R7 traits (see [`host`]) with zero Qt and zero async runtime dependencies:
//!
//! | Module | C++ origin | Responsibility |
//! |---|---|---|
//! | [`host`] | — | Narrow R7 seams: [`host::StateFs`], [`host::MemStateFs`], [`host::SystemClock`] |
//! | [`http`] | `src/cli/http.{h,cpp}` | Strict RFC 9112 HTTP/1.1 parser & pure state-machine server |
//! | [`oauth`] | `src/cli/oauth.{h,cpp}` | PBKDF2-HMAC-SHA256 passwords, PKCE S256, persistent OAuth state |
//! | [`authserver`] | `src/cli/authserver.{h,cpp}` | OAuth 2.1 + RFC 9728/8414/7591/CIMD authorization server |
//! | [`mcpremote`] | `src/cli/mcpremote.{h,cpp}` | Remote MCP Streamable HTTP + OAuth server & password/client CLI |
//! | [`hooks`] | `src/cli/hooks.cpp` | `brulion-webhook` HTTP relay to the running app's `chatHook` IPC |
//! | [`hostsync`] | `src/cli/hostsync.{h,cpp}` | Periodic, coalesced Nextcloud WebDAV sync driver for `acp serve` |
//! | [`acp::trust`] | `src/cli/acptrust.{h,cpp}` | Tailnet whois / Serve header codeless-pairing trust policy |
//! | [`acp::devices`] | `src/cli/acpdevices.{h,cpp}` | Multi-device thread publication, watch, inbox long-poll & relay |
//! | [`acp::terminals`] | `src/cli/acpterminals.{h,cpp}` | Interactive remote PTY terminals (`projects/<id>/terminals`) |
//! | [`acp::usage`] | `src/cli/acpusage.cpp` | Local agent usage & rate-limit reporting (`acp usage`) |
//! | [`acp::agent`] | `src/cli/acpagent.{h,cpp}` | Brulion itself as an ACP stdio agent (`brulion-cli acp`) |
//! | [`acp::host`] | `src/cli/acphost.{h,cpp}` | Remote ACP host (`acp serve`) & `acp pair`/`clients`/`grant`/`revoke` |

#![forbid(unsafe_code)]

pub mod acp;
pub mod authserver;
pub mod cli_types;
pub mod hooks;
pub mod host;
pub mod hostsync;
pub mod http;
pub mod mcpremote;
pub mod oauth;
