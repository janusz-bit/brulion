//! The program: arguments, one command, output (`run.cpp`).

use std::io::{BufRead, Write};

use brulion_dates::{language_code, ui_locale_for};
use brulion_qtjson::{JsonFormat, Value, to_json};

use crate::args::parse_arguments;
use crate::context::Context;
use crate::execute::{execute, exit_code};
use crate::mcp::{McpPolicy, serve};
use crate::output::{envelope, for_terminal, render_text};
use crate::registry::{Command, help_text};
use crate::types::CommandResult;

/// The streams of a run, and whether the outputs are terminals (a terminal gets
/// [`for_terminal`]'s text, a pipe or a file every byte).
pub struct Streams<'a> {
    pub stdin: &'a mut dyn BufRead,
    pub stdout: &'a mut dyn Write,
    pub stderr: &'a mut dyn Write,
    pub stdout_is_terminal: bool,
    pub stderr_is_terminal: bool,
}

impl std::fmt::Debug for Streams<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Streams")
            .field("stdout_is_terminal", &self.stdout_is_terminal)
            .field("stderr_is_terminal", &self.stderr_is_terminal)
            .finish_non_exhaustive()
    }
}

/// The language of messages for people (docs/CLI.md "Language"): "pl" when the system's UI
/// language is Polish (on Linux `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`), "de" when German,
/// "en" otherwise — also for "C" and when no language is set.
pub fn message_language(env: &dyn Fn(&str) -> Option<String>) -> &'static str {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(list) = env("LANGUAGE") {
        candidates.extend(list.split(':').map(str::to_owned));
    }
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(value) = env(name) {
            candidates.push(value);
        }
    }
    for candidate in candidates {
        let name = candidate.trim();
        if name.is_empty() {
            continue;
        }
        let first = name.split(['.', '@']).next().unwrap_or("");
        if first == "C" || first == "POSIX" {
            return "en";
        }
        if let Some(locale) = ui_locale_for(name) {
            return language_code(locale);
        }
    }
    "en"
}

/// `text` to a stream: every byte to a pipe or a file, to a terminal without the control
/// characters a note's text or a file's name may carry ([`for_terminal`]).
fn write_to(stream: &mut dyn Write, is_terminal: bool, text: &str) {
    let shown;
    let bytes = if is_terminal {
        shown = for_terminal(text);
        shown.as_bytes()
    } else {
        text.as_bytes()
    };
    let _ = stream.write_all(bytes);
    let _ = stream.flush();
}

/// Prints a command's result as the run's format asks and gives the exit code.
pub(crate) fn output(
    ctx: &Context,
    command: Option<&Command>,
    result: &CommandResult,
    streams: &mut Streams<'_>,
) -> i32 {
    output_with_vault(&ctx.globals, ctx.vault_root(), command, result, streams)
}

/// Prints a command's result using explicit `globals` and `vault_root` (used by server
/// entrypoints that consume [`Context`]).
pub(crate) fn output_with_vault(
    globals: &crate::types::Globals,
    vault_root: &str,
    command: Option<&Command>,
    result: &CommandResult,
    streams: &mut Streams<'_>,
) -> i32 {
    let mut print = |text: &str| write_to(streams.stdout, streams.stdout_is_terminal, text);
    if result.raw {
        print(&result.text);
    } else if globals.format == "text" {
        print(&render_text(result));
    } else {
        let doc = Value::Object(envelope(vault_root, command, result));
        if globals.compact {
            print(&to_json(&doc, JsonFormat::Compact));
            print("\n");
        } else {
            print(&to_json(&doc, JsonFormat::Indented));
        }
    }
    exit_code(result)
}

/// Runs the command line: `argv[0]` is the program's path, the rest its arguments; returns the
/// exit code (docs/CLI.md "Exit codes"). `context` brings the environment, the settings and the
/// notebook's opener ([`Context::new`] for the process's own).
///
/// All 203 registered commands run in Rust (`mcp`, `mcp serve`, `acp serve`, `acp agent`,
/// `app hooks serve`, `clip host`, and every command handler). The catalogs compiled into tables
/// (R12's `build.rs`, [`message_language`]) wait for the Qt removal: texts are English until then.
pub fn run(argv: &[String], mut context: Context, streams: &mut Streams<'_>) -> i32 {
    let program_path = argv.first().map(String::as_str).unwrap_or("brulion-cli");
    let arguments: &[String] = argv.get(1..).unwrap_or(&[]);
    // `brulion cli …` hands over argv starting at "cli".
    let file_name = program_path.rsplit('/').next().unwrap_or(program_path);
    let program = if file_name == "cli" {
        "brulion cli"
    } else {
        "brulion-cli"
    };

    // Chrome passes chrome-extension://…/, Firefox the manifest path and the extension id — both
    // without `clip host` (docs/CLIPPER.md "The host").
    if brulion_clipper::is_native_messaging_launch(arguments) {
        context.program = program.to_owned();
        return crate::commands::clip::serve_clip_host(&context, streams.stdin, streams.stdout);
    }

    let inv = parse_arguments(arguments);
    context.globals = inv.globals.clone();
    context.program = program.to_owned();
    if inv.globals.help && inv.error.is_none() {
        let help = CommandResult {
            text: help_text(program, inv.command),
            raw: true,
            ..CommandResult::default()
        };
        return output(&context, inv.command, &help, streams);
    }
    if let Some(error) = inv.error {
        return output(
            &context,
            inv.command,
            &CommandResult::failure(error),
            streams,
        );
    }
    let Some(command) = inv.command else {
        return output(
            &context,
            None,
            &CommandResult::failure(crate::types::CliError::new(
                crate::types::EXIT_INTERNAL,
                "internal",
                "no command",
            )),
            streams,
        );
    };
    if command.def.id == "clip.host" {
        return crate::commands::clip::serve_clip_host(&context, streams.stdin, streams.stdout);
    }
    if command.def.id == "mcp" {
        // The MCP server speaks English, whatever the system: its client is a program (an AI
        // agent), and its tool descriptions are English too.
        let flag = |name: &str| inv.args.value(name).to_bool();
        let raw_preset = inv.args.value("preset").to_qstring().trim().to_owned();
        let session_preset = if raw_preset.is_empty() {
            None
        } else if brulion_app_shell::is_valid_preset_id(&raw_preset) {
            Some(raw_preset)
        } else {
            return output(
                &context,
                Some(command),
                &CommandResult::failure(crate::types::CliError::new(
                    crate::types::EXIT_USAGE,
                    "bad_preset",
                    brulion_tr::tr!("brulion::cli", "Invalid preset id: %1", raw_preset),
                )),
                streams,
            );
        };
        let mut session_toolsets = std::collections::BTreeMap::new();
        let raw_toolsets: Vec<String> = match inv.args.value("toolset") {
            Value::Array(items) => items.iter().map(Value::to_qstring).collect(),
            Value::String(s) => vec![s.as_str().to_owned()],
            _ => Vec::new(),
        };
        for spec in raw_toolsets {
            let trimmed_spec = spec.trim();
            if trimmed_spec.is_empty() {
                continue;
            }
            let Some((raw_key, raw_val)) = trimmed_spec.rsplit_once('=') else {
                return output(
                    &context,
                    Some(command),
                    &CommandResult::failure(crate::types::CliError::new(
                        crate::types::EXIT_USAGE,
                        "bad_toolset",
                        brulion_tr::tr!(
                            "brulion::cli",
                            "Invalid --toolset `%1` (expected `<plugin>:<toolset>=on|off`)",
                            trimmed_spec
                        ),
                    )),
                    streams,
                );
            };
            let key = raw_key.trim();
            if brulion_app_shell::parse_toolset_key(key).is_none() {
                return output(
                    &context,
                    Some(command),
                    &CommandResult::failure(crate::types::CliError::new(
                        crate::types::EXIT_USAGE,
                        "bad_toolset",
                        brulion_tr::tr!(
                            "brulion::cli",
                            "Invalid toolset key `%1` (expected `<plugin>:<toolset>=on|off`)",
                            key
                        ),
                    )),
                    streams,
                );
            }
            let enabled = match raw_val.trim().to_ascii_lowercase().as_str() {
                "on" | "true" | "1" => true,
                "off" | "false" | "0" => false,
                _ => {
                    return output(
                        &context,
                        Some(command),
                        &CommandResult::failure(crate::types::CliError::new(
                            crate::types::EXIT_USAGE,
                            "bad_toolset",
                            brulion_tr::tr!(
                                "brulion::cli",
                                "Invalid --toolset state `%1` (expected on or off)",
                                raw_val.trim()
                            ),
                        )),
                        streams,
                    );
                }
            };
            session_toolsets.insert(key.to_owned(), enabled);
        }
        let policy = McpPolicy {
            read_only: inv.globals.read_only || flag("readOnly"),
            allow_destructive: inv.globals.allow_destructive || flag("allowDestructive"),
            app_control: flag("appControl"),
            app_chat: flag("appChat"),
            no_notes: flag("noNotes"),
            // An agent on another computer than the app: its app tools go through acp serve's
            // tunnel.
            tunnelled: context
                .env("BRULION_APP_SOCKET")
                .is_some_and(|socket| !socket.trim().is_empty()),
            app_device: simplified_left(&context.env("BRULION_APP_DEVICE").unwrap_or_default(), 80),
            session_preset,
            session_toolsets,
            ..McpPolicy::default()
        };
        return serve(&mut context, &policy, streams.stdin, streams.stdout);
    }
    if command.def.id == "mcp.serve" {
        return crate::commands::serve::serve_remote_mcp(context, command, &inv.args, streams);
    }
    if command.def.id == "acp.serve" {
        return crate::commands::serve::serve_acp_host(&mut context, command, &inv.args, streams);
    }
    if command.def.id == "acp.agent" {
        return crate::commands::serve::serve_acp_agent(&mut context, command, &inv.args, streams);
    }
    if command.def.id == "app.hooks.serve" {
        return crate::commands::serve::serve_app_hooks(&mut context, command, &inv.args, streams);
    }
    let result = execute(&mut context, command, &inv.args);
    output(&context, Some(command), &result, streams)
}

/// `QString::simplified().left(n)` (n in UTF-16 units).
fn simplified_left(text: &str, n: usize) -> String {
    let simple = brulion_qt::simplified(text);
    brulion_qt::left(&simple, n).to_owned()
}
