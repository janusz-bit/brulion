//! Brulion's command line in Rust — the Rust side of `src/cli` (docs/RUST.md, Phase 6; docs/CLI.md
//! is the user's manual). The JSON it prints does not change (R8): `{ok, command, vault, result |
//! error, warnings}` with its error codes and exit codes, scripts and AI agents parse it.
//!
//! This is the framework around the commands; the binary is `brulion-cli-rs` while the C++
//! `brulion-cli` ships.
//!
//! | Part (C++) | Here |
//! |---|---|
//! | arguments: global options, the command's words, values, errors (`args.cpp`) | [`args`]: [`parse_arguments`], [`check_arguments`] |
//! | the registry: descriptors, usage, help, JSON Schema, completion (`registry.cpp`, `cli_p.h`) | [`registry`]: [`registry::commands`], [`registry::help_text`], [`registry::input_schema`], [`registry::schema_document`], [`registry::completion_script`]; the 183 descriptors are `registry/defs.rs`, generated from the C++ by `tools/gen_registry.py` |
//! | the envelope, the text for people, unified diffs, the terminal's safe text (`output.cpp`) | [`output`] |
//! | running one command: policy checks, warnings, exit codes (`context.cpp`) | [`execute`] |
//! | the run's context and one call's helpers (`context.cpp`, `cli_p.h`) | [`context`] |
//! | the program (`run.cpp`) | [`run`] |
//! | the MCP server's protocol layer: JSON-RPC over stdio, `initialize`, `tools/list`, `tools/call` (`mcp.cpp`, `mcp_p.h`) | [`mcp`] |
//! | the commands that need no notebook (`commands_meta.cpp`, `commands_tools.cpp`) | [`commands`]: `version`, `help`, `schema`, `completion`, `init`, `date parse`, `calc` |
//!
//! # What waits for other ports
//!
//! * **The notebook** (`brulion-notebook`, being ported in another stream): every command that
//!   opens it — 150-odd of the 183 — answers `not_ported` (exit 1) for now. The seam is
//!   [`context::NotebookOpener`] / [`context::Notebook`]; [`context::Call`] has no `page()`,
//!   `vault_path()`, `edit()` or `lock()` yet (they come with the notebook's types).
//! * **The settings file** (QSettings' INI, `brulion-qsettings`): [`context::Settings`], with no
//!   implementation here ([`context::NoSettings`]); the app's language, current notebook and
//!   recent ones are unknown to this binary until it lands.
//! * **Translations**: texts go through `tr!` in the context `brulion::cli` (the C++ catalogs'),
//!   but the catalogs compiled into tables (R12's `build.rs`) are the first binary without Qt's
//!   work: until then this binary prints English. [`run::message_language`] says which language
//!   it will load.
//! * **The servers and clients** `mcp serve`, `acp serve`, `acp agent`, `app hooks serve`, the
//!   remote control behind `app …` (`brulion-ipc`), `clip …`, `uri …` (`brulion-automation`),
//!   `import` (`brulion-io`).
//! * `-v`'s diagnostics on standard error (Qt's message handler).
//!
//! # Differences from the C++
//!
//! * `version` has no Qt: its `qt` is "" and `plugins.*.found` is false (no plugins over
//!   llama.cpp), which is what a build without them says.
//! * Positions in output that the C++ counts in UTF-16 units (`date parse`'s `matched`) are
//!   converted from this crate's byte offsets (R5) where they leave the program.
//! * `--profile` stands for `BRULION_PROFILE` through [`Context::env`]; the process's environment
//!   is not changed.

#![forbid(unsafe_code)]

pub mod args;
pub mod commands;
pub mod context;
pub mod execute;
pub mod mcp;
mod mcp_texts;
mod notes;
pub mod output;
pub mod registry;
pub mod run;
pub mod types;

pub use args::{check_arguments, parse_arguments};
pub use context::{Call, Context, Handler};
pub use execute::{execute, exit_code};
pub use run::{Streams, run};
pub use types::{CliError, CommandResult, Globals, Invocation};
