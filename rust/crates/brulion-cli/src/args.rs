//! The command line: global options, the command's words, its arguments (`args.cpp`,
//! docs/CLI.md "Usage"), and the checking of JSON arguments (the MCP path).

use brulion_dates::ui_locale_for;
use brulion_qt::string_to_i64;
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;

use crate::context::{is_valid_profile_name, parse_fixed_now};
use crate::registry::{ArgType, Command, commands, find_command, option_name};
use crate::types::{CliError, EXIT_USAGE, Globals, Invocation};

/// Global options that take a value, with the field they fill.
fn value_field<'g>(g: &'g mut Globals, name: &str) -> Option<&'g mut String> {
    match name {
        "--vault" => Some(&mut g.vault),
        "--state-dir" => Some(&mut g.state_dir),
        "--format" => Some(&mut g.format),
        "--now" => Some(&mut g.now),
        "--lang" => Some(&mut g.lang),
        "--profile" => Some(&mut g.profile),
        _ => None,
    }
}

/// Global flags, with the field they set.
fn flag_field<'g>(g: &'g mut Globals, name: &str) -> Option<&'g mut bool> {
    match name {
        "--no-history" => Some(&mut g.no_history),
        "--compact" => Some(&mut g.compact),
        "--dry-run" => Some(&mut g.dry_run),
        "--diff" => Some(&mut g.diff),
        "--read-only" => Some(&mut g.read_only),
        "--allow-destructive" => Some(&mut g.allow_destructive),
        "--stdin" => Some(&mut g.stdin_text),
        "-v" | "--verbose" => Some(&mut g.verbose),
        "-h" | "--help" => Some(&mut g.help),
        _ => None,
    }
}

fn usage(code: &str, message: String) -> CliError {
    CliError::new(EXIT_USAGE, code, message)
}

/// An option as written: `--name`, or `--name=value` (a long option with its value).
struct OptionParts {
    name: String,
    value: Option<String>,
}

fn split_option(a: &str) -> OptionParts {
    if let Some(eq) = a.find('=')
        && eq > 0
        && a.starts_with("--")
    {
        return OptionParts {
            name: a[..eq].to_owned(),
            value: Some(a[eq + 1..].to_owned()),
        };
    }
    OptionParts {
        name: a.to_owned(),
        value: None,
    }
}

/// A flag's value: on, unless `--flag=…` says something other than true or 1.
fn flag_value(option: &OptionParts) -> bool {
    match &option.value {
        None => true,
        Some(v) => v == "true" || v == "1",
    }
}

/// Do `words` begin a command's id ("page", "page read")?
fn is_command_prefix(words: &[String]) -> bool {
    let prefix = words.join(".");
    let dotted = format!("{prefix}.");
    commands()
        .iter()
        .any(|c| c.def.id == prefix || c.def.id.starts_with(&dotted))
}

/// Commands whose first word alone means a subcommand ("journal" = "journal read").
fn default_subcommand(word: &str) -> Option<&'static str> {
    match word {
        "journal" => Some("journal.read"),
        "week" => Some("week.read"),
        "month" => Some("month.read"),
        "app" => Some("app.open"),
        _ => None,
    }
}

/// The command the longest run of `words` names (else the first word's default subcommand) and
/// how many of the words its name takes; `(None, 0)` when none.
fn command_of(words: &[String]) -> (Option<&'static Command>, usize) {
    for k in (1..=words.len()).rev() {
        if let Some(c) = find_command(&words[..k].join(".")) {
            return (Some(c), k);
        }
    }
    if let Some(first) = words.first()
        && let Some(id) = default_subcommand(first)
    {
        return (find_command(id), 1);
    }
    (None, 0)
}

/// The values of `--format`, `--lang`, `--now` and `--profile`.
fn check_globals(g: &Globals) -> Option<CliError> {
    if g.format != "json" && g.format != "text" {
        return Some(
            usage(
                "bad_format",
                tr!("brulion::cli", "--format is json or text"),
            )
            .detail("format", g.format.as_str()),
        );
    }
    if !g.lang.is_empty() && ui_locale_for(&g.lang).is_none() {
        return Some(
            usage("bad_lang", tr!("brulion::cli", "--lang is en, pl or de"))
                .detail("lang", g.lang.as_str()),
        );
    }
    if !g.now.is_empty() && parse_fixed_now(&g.now).is_none() {
        return Some(
            usage(
                "bad_now",
                tr!(
                    "brulion::cli",
                    "--now takes \"YYYY-MM-DD HH:mm\" (local time)"
                ),
            )
            .detail("now", g.now.as_str()),
        );
    }
    if !(g.profile.is_empty() || is_valid_profile_name(&g.profile)) {
        return Some(
            usage(
                "bad_profile",
                tr!(
                    "brulion::cli",
                    "--profile takes a name of letters, digits, “-” and “_” (at most 32)"
                ),
            )
            .detail("profile", g.profile.as_str()),
        );
    }
    None
}

/// The value of `option` at position `i`: after its `=`, else the next argument (`i` advanced to
/// it); `None` with the invocation's error when there is none.
fn value_of(
    arguments: &[String],
    inv: &mut Invocation,
    i: &mut usize,
    option: &OptionParts,
) -> Option<String> {
    if let Some(value) = &option.value {
        return Some(value.clone());
    }
    if *i + 1 < arguments.len() {
        *i += 1;
        return Some(arguments[*i].clone());
    }
    inv.error = Some(
        usage(
            "missing_value",
            tr!("brulion::cli", "%1 needs a value", option.name),
        )
        .detail("option", option.name.as_str()),
    );
    None
}

/// A global option at position `i`: true when handled (`i` advanced past its value).
fn global(arguments: &[String], inv: &mut Invocation, i: &mut usize) -> bool {
    let option = split_option(&arguments[*i]);
    if value_field(&mut inv.globals, &option.name).is_some() {
        if let Some(value) = value_of(arguments, inv, i, &option)
            && let Some(field) = value_field(&mut inv.globals, &option.name)
        {
            *field = value;
        }
        return true;
    }
    if let Some(flag) = flag_field(&mut inv.globals, &option.name) {
        *flag = flag_value(&option);
        return true;
    }
    false
}

/// Parses the command line (without the program's name).
pub fn parse_arguments(arguments: &[String]) -> Invocation {
    let mut inv = Invocation::default();
    let n = arguments.len();

    // The command's words come first (after global options): the longest run naming a command.
    let mut command_words: Vec<String> = Vec::new();
    let mut i = 0;
    while i < n && inv.error.is_none() {
        let a = &arguments[i];
        if a.starts_with('-') && a != "-" {
            if a == "--version" && command_words.is_empty() {
                command_words.push("version".to_owned());
                i += 1;
                continue;
            }
            if global(arguments, &mut inv, &mut i) {
                i += 1;
                continue;
            }
            break; // the command's own options start here
        }
        let mut candidate = command_words.clone();
        candidate.push(a.clone());
        if !is_command_prefix(&candidate) {
            break;
        }
        command_words.push(a.clone());
        i += 1;
    }
    if inv.error.is_some() {
        return inv;
    }
    let (command, used) = command_of(&command_words);
    if inv.globals.help {
        inv.command = command;
        inv.help_topic = command.map(|c| c.def.id.to_owned()).unwrap_or_default();
        if command.is_none() && (i < n || !command_words.is_empty()) {
            let mut topic = command_words.clone();
            topic.extend(arguments[i.min(n)..].iter().cloned());
            let topic = topic.join(" ");
            inv.error = Some(
                usage(
                    "unknown_command",
                    tr!("brulion::cli", "Unknown command: %1", topic),
                )
                .detail("command", topic.as_str()),
            );
        }
        return inv;
    }
    let Some(command) = command else {
        let mut given = command_words.clone();
        if let Some(next) = arguments.get(i) {
            given.push(next.clone());
        }
        let given = given.join(" ");
        inv.error = Some(if given.is_empty() {
            usage(
                "no_command",
                tr!("brulion::cli", "No command given (try: help)"),
            )
        } else {
            usage(
                "unknown_command",
                tr!("brulion::cli", "Unknown command: %1 (try: help)", given),
            )
            .detail("command", given.as_str())
        });
        return inv;
    };
    inv.command = Some(command);

    // Its arguments: options (anywhere), positional words in order, global options too. Words
    // the command's name did not take are its first positional arguments.
    let mut positional: Vec<String> = command_words[used..].to_vec();
    let mut args = Object::new();
    let mut dashdash = false;
    while i < n {
        let a = &arguments[i];
        if dashdash || !a.starts_with('-') || a == "-" {
            positional.push(a.clone());
            i += 1;
            continue;
        }
        if a == "--" {
            dashdash = true;
            i += 1;
            continue;
        }
        let option = split_option(a);
        let found =
            command.def.args.iter().find(|candidate| {
                !candidate.positional && option_name(candidate.name) == option.name
            });
        let handled_by_cmd = found.is_some_and(|arg| arg.ty != ArgType::Bool);
        if !handled_by_cmd && global(arguments, &mut inv, &mut i) {
            if inv.error.is_some() {
                return inv;
            }
            i += 1;
            continue;
        }
        let Some(arg) = found else {
            inv.error = Some(
                usage(
                    "unknown_option",
                    tr!(
                        "brulion::cli",
                        "Unknown option %1 for %2",
                        option.name,
                        command.name()
                    ),
                )
                .detail("option", option.name.as_str()),
            );
            return inv;
        };
        if arg.ty == ArgType::Bool {
            args.insert(arg.name, flag_value(&option));
            i += 1;
            continue;
        }
        let Some(value) = value_of(arguments, &mut inv, &mut i, &option) else {
            return inv;
        };
        if command.def.id == "mcp" && arg.name == "toolset" {
            let mut items = match args.get(arg.name) {
                Some(Value::Array(arr)) => arr.clone(),
                Some(Value::String(s)) => vec![Value::from(s.as_str())],
                _ => Vec::new(),
            };
            items.push(Value::from(value));
            args.insert(arg.name, Value::Array(items));
        } else {
            args.insert(arg.name, value);
        }
        i += 1;
    }
    for a in command.def.args {
        if !a.positional || positional.is_empty() || args.contains_key(a.name) {
            continue;
        }
        if a.rest {
            args.insert(a.name, positional.join(" "));
            positional.clear();
        } else {
            args.insert(a.name, positional.remove(0));
        }
    }
    if !positional.is_empty() {
        let listed = positional.join(" ");
        let words: Vec<Value> = positional.iter().map(|w| Value::from(w.as_str())).collect();
        inv.error = Some(
            usage(
                "extra_arguments",
                tr!("brulion::cli", "Too many arguments: %1", listed),
            )
            .detail("arguments", words),
        );
        return inv;
    }
    inv.error = check_globals(&inv.globals);
    if inv.error.is_none() {
        inv.args = args;
    }
    inv
}

/// The error of an argument of the wrong type; `message` is a whole sentence with `%1` for the
/// argument's name (translated).
fn wrong_type(key: &str, message: &str) -> CliError {
    usage("bad_argument", brulion_qt::arg(message, &[key])).detail("argument", key)
}

/// Validates and completes JSON arguments (MCP `tools/call`, and the parsed command line):
/// types, required arguments, enum values; unknown keys refused.
pub fn check_arguments(command: &Command, args: &Object) -> Result<Object, CliError> {
    let mut out = Object::new();
    for (key, v) in args.iter() {
        let key = key.as_str();
        let Some(arg) = command.def.args.iter().find(|a| a.name == key) else {
            return Err(usage(
                "unknown_argument",
                tr!("brulion::cli", "Unknown argument %1", key),
            )
            .detail("argument", key));
        };
        match arg.ty {
            ArgType::Bool => {
                if !v.is_bool() {
                    return Err(wrong_type(
                        key,
                        &tr!("brulion::cli", "%1 must be true or false"),
                    ));
                }
                out.insert(arg.name, v.clone());
            }
            ArgType::Int => {
                if v.is_double() && v.to_double() == v.to_integer() as f64 {
                    out.insert(arg.name, v.to_integer());
                    continue;
                }
                let n = string_to_i64(v.to_qstring().trim());
                match n {
                    Some(n) if v.is_string() => out.insert(arg.name, n),
                    _ => {
                        return Err(wrong_type(
                            key,
                            &tr!("brulion::cli", "%1 must be a whole number"),
                        ));
                    }
                }
            }
            ArgType::Enum => {
                let value = v.to_qstring().trim().to_lowercase();
                let known = v.is_string() && arg.values.contains(&value.as_str());
                if !known {
                    let values = arg.values.join(", ");
                    return Err(wrong_type(
                        key,
                        &tr!("brulion::cli", "%1 must be one of: %2", "%1", values),
                    ));
                }
                out.insert(arg.name, value);
            }
            _ => {
                if !v.is_string() {
                    return Err(wrong_type(key, &tr!("brulion::cli", "%1 must be a string")));
                }
                out.insert(arg.name, v.clone());
            }
        }
    }
    for a in command.def.args {
        let provided = a.from_stdin || out.contains_key(a.name);
        if a.required && !provided {
            let shown = if a.positional {
                a.name.to_owned()
            } else {
                option_name(a.name)
            };
            return Err(usage(
                "missing_argument",
                tr!("brulion::cli", "Missing argument: %1", shown),
            )
            .detail("argument", a.name));
        }
    }
    Ok(out)
}
