//! The command registry (`registry.cpp`, `cli_p.h`): one table describes every command once; the
//! argv parser ([`crate::args`]), the generated help, `schema` (JSON Schema) and the MCP server's
//! `tools/list` all come from it.
//!
//! The descriptors are [`defs::COMMANDS`], generated from the C++ registry by
//! `tools/gen_registry.py` (183 commands, in `registry.cpp`'s order); the handlers are
//! [`crate::commands::handler_for`]'s — those not ported yet answer `not_ported`.

mod defs;
mod help;
mod schema;

use std::ops::Deref;
use std::sync::OnceLock;

pub use help::{completion_script, help_text};
pub use schema::{input_schema, schema_document};

use crate::context::Handler;

/// How an argument is read and described (`ArgType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgType {
    /// A word or a name.
    String,
    /// Note text (may come from `--stdin`).
    Text,
    Int,
    /// A flag.
    Bool,
    /// One of `values`.
    Enum,
    /// A page or item reference (docs/CLI.md "References").
    Ref,
    /// A date phrase ("jutro", "w piątek 18:00", "2026-10-15").
    Date,
    /// A vault path (folders).
    Path,
}

/// One argument of a command (`Arg`). `name` is the JSON key (camelCase); on the command line
/// `--kebab-case` ([`option_name`]).
#[derive(Debug)]
pub struct ArgDef {
    pub name: &'static str,
    pub ty: ArgType,
    pub help: &'static str,
    pub required: bool,
    pub positional: bool,
    /// Takes the remaining positional words, joined by spaces.
    pub rest: bool,
    /// `--stdin` provides it.
    pub from_stdin: bool,
    /// The values of an [`ArgType::Enum`].
    pub values: &'static [&'static str],
}

/// A command as the registry describes it (`Command` without its handler). The English texts
/// (`summary`, `help`, the arguments' `help`) are marked for translation in the context
/// `brulion::cli`: the help printed for people translates them, `schema`, `help --json` and the
/// MCP tool descriptions keep the English source, stable for programs.
#[derive(Debug)]
pub struct CommandDef {
    /// "page.read": `page read` on the command line, `brulion_page_read` in MCP.
    pub id: &'static str,
    /// One line.
    pub summary: &'static str,
    /// More, for `help <command>` and the MCP tool description ("" = none).
    pub help: &'static str,
    pub args: &'static [ArgDef],
    /// Changes notes (refused with `--read-only`).
    pub writes: bool,
    /// Needs `--allow-destructive`.
    pub destructive: bool,
    pub needs_vault: bool,
    /// Offered as an MCP tool.
    pub mcp: bool,
    /// Drives the running app through its remote control: an MCP tool only with
    /// `mcp --app-control`.
    pub app_control: bool,
    /// The running app's AI chat (`app chat …`): an MCP tool also with `mcp --app-chat`.
    pub app_chat: bool,
    /// "task.set" for `task done` ("" = none).
    pub alias_of: &'static str,
}

/// A command: its descriptor and its handler. Dereferences to the descriptor.
#[derive(Debug)]
pub struct Command {
    pub def: &'static CommandDef,
    pub run: Handler,
}

impl Deref for Command {
    type Target = CommandDef;

    fn deref(&self) -> &CommandDef {
        self.def
    }
}

impl Command {
    /// The words of the id: "page.read" → `["page", "read"]`.
    pub fn words(&self) -> Vec<&'static str> {
        self.def.id.split('.').collect()
    }

    /// The command as typed: "page read".
    pub fn name(&self) -> String {
        self.words().join(" ")
    }

    /// The usage line: `brulion-cli task add <text>… [--due <date>] [--stdin]`.
    pub fn usage(&self, program: &str) -> String {
        let mut parts = vec![program.to_owned(), self.name()];
        for a in self.def.args.iter().filter(|a| a.positional) {
            let mut p = placeholder(a);
            if a.rest {
                p.push('…');
            }
            parts.push(if a.required { p } else { format!("[{p}]") });
        }
        for a in self.def.args.iter().filter(|a| !a.positional) {
            let p = placeholder(a);
            let opt = if p.is_empty() {
                option_name(a.name)
            } else {
                format!("{} {p}", option_name(a.name))
            };
            parts.push(if a.required { opt } else { format!("[{opt}]") });
        }
        if self.def.args.iter().any(|a| a.from_stdin) {
            parts.push("[--stdin]".to_owned());
        }
        parts.join(" ")
    }
}

/// Every command, in help order.
pub fn commands() -> &'static [Command] {
    static ALL: OnceLock<Vec<Command>> = OnceLock::new();
    ALL.get_or_init(|| {
        defs::COMMANDS
            .iter()
            .map(|def| Command {
                def,
                run: crate::commands::handler_for(def.id),
            })
            .collect()
    })
}

/// The command with this id ("page.read").
pub fn find_command(id: &str) -> Option<&'static Command> {
    commands().iter().find(|c| c.def.id == id)
}

/// The MCP tool name of a command: "brulion_" + the id with '.' and '-' as '_'
/// ("brulion_task_add", "brulion_app_long_press").
pub fn tool_name(command: &Command) -> String {
    format!("brulion_{}", command.def.id.replace(['.', '-'], "_"))
}

/// "expectHash" → "--expect-hash".
pub fn option_name(arg_name: &str) -> String {
    let mut out = String::from("--");
    for c in arg_name.chars() {
        if c.is_uppercase() {
            out.push('-');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// What the usage line shows for an argument: `<text>`, `<n>`, `a|b|c` …; "" for a flag.
pub(crate) fn placeholder(arg: &ArgDef) -> String {
    match arg.ty {
        ArgType::Text => "<text>".to_owned(),
        ArgType::Int => "<n>".to_owned(),
        ArgType::Ref => "<ref>".to_owned(),
        ArgType::Date => "<date>".to_owned(),
        ArgType::Path => "<path>".to_owned(),
        ArgType::Enum => arg.values.join("|"),
        ArgType::Bool => String::new(),
        ArgType::String => format!("<{}>", arg.name),
    }
}
