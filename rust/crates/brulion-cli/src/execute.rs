//! Running one command: the policy checks, the handler, the warnings (`context.cpp`'s
//! `execute()`).

use brulion_qtjson::Object;
use brulion_tr::tr;

use crate::args::check_arguments;
use crate::context::{Call, Context};
use crate::registry::Command;
use crate::types::{CliError, CommandResult, EXIT_OK, EXIT_REFUSED};

/// Runs one command: checks its arguments, the read-only and destructive policy and the notebook,
/// calls its handler and gathers the warnings.
pub fn execute(
    context: &mut Context,
    command: &'static Command,
    raw_args: &Object,
) -> CommandResult {
    let mut refused: Option<CliError> = None;
    let args = match check_arguments(command, raw_args) {
        Ok(args) => args,
        Err(error) => {
            refused = Some(error);
            Object::new()
        }
    };
    if refused.is_none() && command.def.writes && context.globals.read_only {
        refused = Some(CliError::new(
            EXIT_REFUSED,
            "read_only",
            tr!(
                "brulion::cli",
                "%1 writes notes: refused in read-only mode",
                command.name()
            ),
        ));
    }
    if refused.is_none() && command.def.destructive && !context.globals.allow_destructive {
        refused = Some(CliError::new(
            EXIT_REFUSED,
            "destructive_refused",
            tr!(
                "brulion::cli",
                "%1 replaces, moves or removes existing notes: run it with --allow-destructive",
                command.name()
            ),
        ));
    }
    if refused.is_none() && command.def.needs_vault {
        refused = context.resolve_vault().err();
    }
    if let Some(error) = refused {
        return CommandResult::failure(error);
    }
    let mut call = Call::new(context, command, args);
    let mut result = (command.run)(&mut call);
    let mut warnings = std::mem::take(&mut call.warnings);
    for w in std::mem::take(&mut result.warnings) {
        if !warnings.contains(&w) {
            warnings.push(w);
        }
    }
    result.warnings = warnings;
    result
}

/// The exit code of a result.
pub fn exit_code(result: &CommandResult) -> i32 {
    result.error.as_ref().map_or(EXIT_OK, |e| e.exit)
}
