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
//! | the registry: descriptors, usage, help, JSON Schema, completion (`registry.cpp`, `cli_p.h`) | [`registry`]: [`registry::commands`], [`registry::help_text`], [`registry::input_schema`], [`registry::schema_document`], [`registry::completion_script`]; the 200 descriptors are `registry/defs.rs` |
//! | the envelope, the text for people, unified diffs, the terminal's safe text (`output.cpp`) | [`output`] |
//! | running one command: policy checks, warnings, exit codes (`context.cpp`) | [`execute`] |
//! | the run's context and one call's helpers (`context.cpp`, `cli_p.h`) | [`context`] |
//! | the program (`run.cpp`) | [`run`] |
//! | the MCP server's protocol layer: JSON-RPC over stdio, `initialize`, `tools/list`, `tools/call` (`mcp.cpp`, `mcp_p.h`) | [`mcp`] |
//! | the commands that need no notebook (`commands_meta.cpp`, `commands_tools.cpp`) | [`commands`]: `version`, `help`, `schema`, `completion`, `init`, `date parse`, `calc` |
//! | what a call does with the notebook: references, the write lock, edits, the write JSON (`context.cpp`'s `Call`) | `notes` |
//! | pages and folders (`commands_pages.cpp`) | `commands::pages`: `page list\|read\|create\|append\|write\|rename\|move\|delete`, `file delete`, `folder list\|create\|move\|rename\|delete` |
//! | daily, weekly and monthly notes, quick capture (`commands_journal.cpp`) | `commands::journal`: `journal`, `week`, `month` `read\|path\|append`, `capture` |
//! | reading through the index (`commands_index.cpp`) | `commands::index`: `info`, `query`, `base`, `search` (with local `brulion-semantic` hybrid search), `tags`, `tag`, `backlinks`, `links`, `unlinked`, `calendar` |
//! | tasks and reminders (`commands_tasks.cpp`) | `commands::tasks`: `task list\|add\|set\|start\|stop\|time\|depend`, `task done\|doing\|todo\|cancel\|defer`, `remind add\|list\|snooze` |
//! | a shared notebook's comments (`commands_comments.cpp`) | `commands::comments`: `comment list\|add\|resolve\|delete`, over `brulion-comments` |
//! | trash, sync conflicts, templates, offline config | `commands::trash` (`trash list\|restore\|empty`), `commands::conflicts` (`conflict list\|resolve`), `commands::templates` (`template list\|apply`), `commands::config` (`config get\|set`) |
//! | flashcards (`commands_cards.cpp`) | `commands::cards`: `card list\|due\|show\|review\|grade\|notes\|review-note\|stats` over `brulion-extensions`, `card fit` over `brulion-fsrsfit` |
//! | habits and gym (`commands_habits.cpp`, `commands_gym.cpp`) | `commands::habits` (`habit list\|set\|tick\|skip`), `commands::gym` (`gym volume\|weights\|weigh\|exercises\|exercise`) over `brulion-extensions` |
//! | extensions and WASM plugins (`commands_extensions.cpp`) | `commands::extensions`: `extension docs\|list\|show\|check\|run\|eval\|write\|diff\|settings\|copy\|toggle` over `brulion-extensions`, `commands::wasm`: `wasm list\|pack\|check\|run\|toggle` over `brulion-wasm-plugins` |
//! | `brulion://` automation (`commands_uri.cpp`) | `commands::uri`: `uri build\|parse\|run\|open` over `brulion-automation` |
//! | Web Clipper (`commands_clip.cpp`, `cliphost.cpp`, `clipinstall.cpp`) | `commands::clip`: `clip save\|host\|install\|uninstall\|status\|manifest` and the native messaging host over `brulion-clipper` |
//! | `calc page`, `block link`, `history list\|show\|restore` (`commands_tools.cpp`) | `commands::tools` |
//! | importing notes from other apps and formats (`commands_import.cpp`) | `commands::import`: `import`, `import formats`, over `brulion-io` and `brulion-cloudimport` |
//! | publishing targets, preview, run and unpublish (`commands_publish.cpp`) | `commands::publish`: `publish targets\|add\|set\|include\|exclude\|secret\|remove\|preview\|run\|unpublish`, over `brulion-publish` |
//! | external calendars and CalDAV event intents (`commands_calendar.cpp`) | `commands::calendar`: `calendar list\|events\|add\|edit\|delete\|answer`, over `brulion-caldav` |
//! | controlling the running app, live changes and AI chat (`commands_app.cpp`) | `commands::app`: `app open\|today\|capture\|state\|…\|chat …\|hooks serve`, over `brulion-ipc`, `brulion-extensions` and `brulion-acp` |
//! | remote MCP HTTP+OAuth server, ACP remote host, ACP stdio agent, usage (`mcpremote.cpp`, `acphost.cpp`, `acpagent.cpp`, `acpusage.cpp`) | `commands::serve`: `mcp serve\|password\|clients\|revoke`, `acp serve\|pair\|clients\|grant\|revoke\|agent\|usage`, `app hooks serve`, over `brulion-cli-serve` |
//!
//! # What waits for other ports
//!
//! * **The notebook** is `brulion_notebook::Notebook`, opened over the real file system by
//!   [`context::Context::notebook`]; all 200 of 200 registered commands run in Rust.
//! * **The settings file** (QSettings' INI, `brulion-qsettings`): wired by default through
//!   [`context::IniSettings`] (`ui/language`, `vaults/current`, `vaults/recent` docs fallback,
//!   `vaults/followOutsideLinks`), with [`context::Context::with_settings`] for test overrides.
//! * **Translations**: texts go through `tr!` in the context `brulion::cli` (the C++ catalogs'),
//!   but the catalogs compiled into tables (R12's `build.rs`) are the first binary without Qt's
//!   work: until then this binary prints English. [`run::message_language`] says which language
//!   it will load.
//! * **Outbound HTTPS / TLS** for remote `publish`, cloud `import`, and `acp agent` model calls:
//!   the binary installs [`http_driver::default_driver`] (`ureq` over rustls with ring, redirects
//!   only to the same server); [`context::Context::new`] has none, so a library user or a test
//!   stays offline unless it injects one with [`context::Context::with_http`]. `acp serve
//!   --nextcloud`'s sync (`commands::serve_sync`) shares the same transport.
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
//! * The index is read on the calling thread (`info`'s `workers` is 0; the C++ parses on up to
//!   four); `search --semantic` runs hybrid local TF-IDF+n-gram vector search over
//!   `brulion-semantic` (`.brulion/state/semantic-index.bin`); `app.*` IPC transports use Unix
//!   domain sockets (`brulion-ipc::transport`, `cfg(unix)`).

#![forbid(unsafe_code)]

pub mod args;
pub mod commands;
pub mod context;
pub mod execute;
pub mod http_driver;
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
