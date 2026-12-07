//! Shared CLI error and result types for `brulion-cli-serve` (`CliError`, `CommandResult`, exit
//! codes matching `docs/CLI.md` "Exit codes").
//!
//! Kept here so `brulion-cli-serve` has no normal dependency on `brulion-cli`, allowing
//! `brulion-cli` to depend on `brulion-cli-serve` without a Cargo dependency cycle.

use brulion_qtjson::{Object, Value};

/// Exit codes (`docs/CLI.md` "Exit codes"); stable.
pub const EXIT_OK: i32 = 0;
/// A bug or an I/O error.
pub const EXIT_INTERNAL: i32 = 1;
/// Unknown command or option, missing or invalid argument, path outside the notebook.
pub const EXIT_USAGE: i32 = 2;
/// Page, block, line, client, device, or history version not found.
pub const EXIT_NOT_FOUND: i32 = 3;
/// Stale ref, hash mismatch, ambiguous name, target exists, file keeps changing.
pub const EXIT_CONFLICT: i32 = 4;
/// No notebook, not a folder, storage gone, lock timeout, no running app, cannot serve.
pub const EXIT_UNAVAILABLE: i32 = 5;
/// A date phrase, query, or calculation not understood.
pub const EXIT_PARSE: i32 = 6;
/// Refused by policy: `--read-only`, destructive without `--allow-destructive`.
pub const EXIT_REFUSED: i32 = 7;

/// A failed command (`Error` in `cli_p.h`).
#[derive(Clone, Debug, PartialEq)]
pub struct CliError {
    pub exit: i32,
    /// Stable, snake_case (`"not_found"`, `"bad_days"`, …).
    pub code: String,
    /// For people.
    pub message: String,
    pub details: Object,
}

impl CliError {
    pub fn new(exit: i32, code: &str, message: impl Into<String>) -> Self {
        Self {
            exit,
            code: code.to_owned(),
            message: message.into(),
            details: Object::new(),
        }
    }

    /// The same error with `details`.
    pub fn with_details(mut self, details: Object) -> Self {
        self.details = details;
        self
    }

    /// The same error with one more detail entry.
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
    /// `--format text`; `""` = rendered from `value`.
    pub text: String,
    /// Print `text` as it is, whatever the format.
    pub raw: bool,
}

/// No value is JSON `null`, not undefined.
impl Default for CommandResult {
    fn default() -> Self {
        Self {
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
        Self {
            error: Some(error),
            ..Self::default()
        }
    }
}
