//! The shared types of a run: exit codes, errors, results, the global options and the parsed
//! command line (`cli_p.h`).

use brulion_qtjson::{Object, Value};

use crate::registry::Command;

/// Exit codes (docs/CLI.md "Exit codes"); stable.
pub const EXIT_OK: i32 = 0;
/// A bug or an I/O error.
pub const EXIT_INTERNAL: i32 = 1;
/// Unknown command or option, missing or invalid argument, path outside the notebook.
pub const EXIT_USAGE: i32 = 2;
/// Page, block, line or history version not found.
pub const EXIT_NOT_FOUND: i32 = 3;
/// Stale ref, hash mismatch, ambiguous name, target exists, file keeps changing.
pub const EXIT_CONFLICT: i32 = 4;
/// No notebook, not a folder, storage gone, lock timeout, no running app.
pub const EXIT_UNAVAILABLE: i32 = 5;
/// A date phrase, query or calculation not understood.
pub const EXIT_PARSE: i32 = 6;
/// Refused by policy: `--read-only`, destructive without `--allow-destructive`.
pub const EXIT_REFUSED: i32 = 7;

/// A failed command (`Error` in `cli_p.h`).
#[derive(Clone, Debug, PartialEq)]
pub struct CliError {
    pub exit: i32,
    /// Stable, snake_case ("not_found", "stale_ref", …).
    pub code: String,
    /// For people.
    pub message: String,
    pub details: Object,
}

impl CliError {
    pub fn new(exit: i32, code: &str, message: impl Into<String>) -> Self {
        CliError {
            exit,
            code: code.to_owned(),
            message: message.into(),
            details: Object::new(),
        }
    }

    /// The same with `details`.
    pub fn with_details(mut self, details: Object) -> Self {
        self.details = details;
        self
    }

    /// The same with one more detail.
    pub fn detail(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.details.insert(key, value);
        self
    }
}

/// What a command gives back (`Result` in `cli_p.h`).
#[derive(Clone, Debug, PartialEq)]
pub struct CommandResult {
    /// The envelope's `result`.
    pub value: Value,
    /// `[{code, message, details?}]`.
    pub warnings: Vec<Value>,
    /// Failed (the envelope's `error`).
    pub error: Option<CliError>,
    /// `--format text`; "" = rendered from `value`.
    pub text: String,
    /// Print `text` as it is, whatever the format (completion scripts, help).
    pub raw: bool,
}

/// No value is JSON `null` (a default `QJsonValue`), not undefined.
impl Default for CommandResult {
    fn default() -> Self {
        CommandResult {
            value: Value::Null,
            warnings: Vec::new(),
            error: None,
            text: String::new(),
            raw: false,
        }
    }
}

impl CommandResult {
    /// A failed result.
    pub fn failure(error: CliError) -> Self {
        CommandResult {
            error: Some(error),
            ..CommandResult::default()
        }
    }
}

/// Options for the whole run (docs/CLI.md "Global options").
#[derive(Clone, Debug, PartialEq)]
pub struct Globals {
    pub vault: String,
    pub state_dir: String,
    pub no_history: bool,
    pub format: String,
    pub compact: bool,
    pub dry_run: bool,
    pub diff: bool,
    pub allow_destructive: bool,
    pub read_only: bool,
    pub verbose: bool,
    pub stdin_text: bool,
    pub now: String,
    pub lang: String,
    /// `--profile`: the app's separate profile (`BRULION_PROFILE`).
    pub profile: String,
    pub help: bool,
}

impl Default for Globals {
    fn default() -> Self {
        Globals {
            vault: String::new(),
            state_dir: String::new(),
            no_history: false,
            format: "json".to_owned(),
            compact: false,
            dry_run: false,
            diff: false,
            allow_destructive: false,
            read_only: false,
            verbose: false,
            stdin_text: false,
            now: String::new(),
            lang: String::new(),
            profile: String::new(),
            help: false,
        }
    }
}

/// The parsed command line.
#[derive(Debug, Default)]
pub struct Invocation {
    pub globals: Globals,
    pub command: Option<&'static Command>,
    pub args: Object,
    pub error: Option<CliError>,
    /// `--help` / `help` without a command: "" = everything.
    pub help_topic: String,
}
