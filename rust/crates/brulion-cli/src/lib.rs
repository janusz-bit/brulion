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
//! | what a call does with the notebook: references, the write lock, edits, the write JSON (`context.cpp`'s `Call`) | `notes` |
//! | pages and folders (`commands_pages.cpp`) | `commands::pages`: `page list\|read\|create\|append\|write\|rename\|move\|delete`, `file delete`, `folder list\|create\|move\|rename\|delete` |
//! | daily, weekly and monthly notes, quick capture (`commands_journal.cpp`) | `commands::journal`: `journal`, `week`, `month` `read\|path\|append`, `capture` |
//! | reading through the index (`commands_index.cpp`) | `commands::index`: `info`, `query`, `base`, `search`, `tags`, `tag`, `backlinks`, `links`, `unlinked`, `calendar` |
//! | tasks and reminders (`commands_tasks.cpp`) | `commands::tasks`: `task list\|add\|set\|start\|stop\|time\|depend`, `task done\|doing\|todo\|cancel\|defer`, `remind add\|list\|snooze` |
//! | a shared notebook's comments (`commands_comments.cpp`) | `commands::comments`: `comment list\|add`, over `brulion-comments` |
//! | flashcards (`commands_cards.cpp`) | `commands::cards`: `card list\|due\|show\|review\|grade\|notes\|review-note\|stats` over `brulion-extensions`, `card fit` over `brulion-fsrsfit` |
//! | habits and gym (`commands_habits.cpp`, `commands_gym.cpp`) | `commands::habits` (`habit list\|set\|tick\|skip`), `commands::gym` (`gym volume\|weights\|weigh\|exercises\|exercise`) over `brulion-extensions` |
//! | extensions (`commands_extensions.cpp`) | `commands::extensions`: `extension docs\|list\|show\|check\|run\|eval\|write\|diff\|settings\|copy` over `brulion-extensions` |
//! | `brulion://` automation (`commands_uri.cpp`) | `commands::uri`: `uri build\|parse\|run\|open` over `brulion-automation` |
//! | Web Clipper (`commands_clip.cpp`, `cliphost.cpp`, `clipinstall.cpp`) | `commands::clip`: `clip save\|host\|install\|uninstall\|status\|manifest` and the native messaging host over `brulion-clipper` |
//! | `calc page`, `block link`, `history list\|show\|restore` (`commands_tools.cpp`) | `commands::tools` |
//!
//! # What waits for other ports
//!
//! * **The notebook** is `brulion_notebook::Notebook`, opened over the real file system by
//!   [`context::Context::notebook`]; the commands of the table above run in Rust. Every other
//!   command that opens it still answers `not_ported` (exit 1): `calendar list|events|add|edit|
//!   delete|answer` (`brulion-caldav`), `import` (`brulion-io` full merge), `publish`
//!   (`brulion-publish`), `app …` (`brulion-ipc`). docs/RUST.md's Phase 6 paragraph lists which
//!   test rows of `tst_cli_process` and `tst_cli_clip` are ported (`tests/commands.rs`,
//!   `tests/clip.rs`) and which wait.
//! * **The settings file** (QSettings' INI, `brulion-qsettings`): [`context::Settings`], with no
//!   implementation here ([`context::NoSettings`]); the app's language, current notebook and
//!   recent ones are unknown to this binary until it lands.
//! * **Translations**: texts go through `tr!` in the context `brulion::cli` (the C++ catalogs'),
//!   but the catalogs compiled into tables (R12's `build.rs`) are the first binary without Qt's
//!   work: until then this binary prints English. [`run::message_language`] says which language
//!   it will load.
//! * **The servers and clients** `mcp serve`, `acp serve`, `acp agent`, `app hooks serve`, the
//!   remote control behind `app …` (`brulion-ipc`), `import` (`brulion-io` full merge), `publish`
//!   (`brulion-publish`).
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
//!   four); `info`'s `gui.running` is false (the single-instance lock is `brulion-ipc`'s);
//!   `search --semantic` answers `semantic_unavailable` (no model plugin); a documentation
//!   notebook as the app's current one gives `no_vault` (the recent notebooks are in the settings
//!   file).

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
