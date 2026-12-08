//! The program end to end (`run.cpp`, `output.cpp`, `context.cpp`'s `execute`): the envelope, the
//! text output, the exit codes of the policy checks, the commands that need no notebook and the
//! MCP server's protocol layer, with in-memory streams.

use std::io::Cursor;

use brulion_cli::commands::find_handler;
use brulion_cli::mcp::{
    McpDispatcher, McpPolicy, handle_line, mcp_protocol_version, mcp_protocol_versions, offered,
    serve,
};
use brulion_cli::output::{envelope, render_text};
use brulion_cli::registry::{commands, find_command, help_text};
use brulion_cli::run::message_language;
use brulion_cli::types::{CliError, CommandResult};
use brulion_cli::{Context, Streams, run};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

/// A context without the process's environment.
fn context() -> Context {
    Context::new().with_environment(Box::new(|_| None))
}

/// Runs the command line `words` (after the program's name): exit code and standard output.
fn cli(words: &[&str]) -> (i32, String) {
    cli_with(context(), words, "")
}

fn cli_with(context: Context, words: &[&str], stdin: &str) -> (i32, String) {
    let mut argv = vec!["brulion-cli".to_owned()];
    argv.extend(words.iter().map(|w| (*w).to_owned()));
    let mut input = Cursor::new(stdin.as_bytes().to_vec());
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let code = {
        let mut streams = Streams {
            stdin: &mut input,
            stdout: &mut out,
            stderr: &mut err,
            stdout_is_terminal: false,
            stderr_is_terminal: false,
        };
        run(&argv, context, &mut streams)
    };
    (code, String::from_utf8(out).expect("UTF-8 output"))
}

fn json(text: &str) -> Object {
    match parse(text.as_bytes()) {
        Ok(Value::Object(o)) => o,
        other => panic!("not an object: {other:?}: {text}"),
    }
}

fn compact(value: impl Into<Value>) -> String {
    to_json(&value.into(), JsonFormat::Compact)
}

fn obj(pairs: &[(&str, Value)]) -> Object {
    let mut o = Object::new();
    for (k, v) in pairs {
        o.insert(*k, v.clone());
    }
    o
}

// ---- the envelope and the text

#[test]
fn envelope_of_a_result_and_of_an_error() {
    let ok = CommandResult {
        value: Value::Object(obj(&[("a", Value::from(1))])),
        ..CommandResult::default()
    };
    let calc = find_command("calc");
    assert_eq!(
        compact(envelope("", calc, &ok)),
        r#"{"command":"calc","ok":true,"result":{"a":1},"vault":null,"warnings":[]}"#
    );
    // No command (a usage error before one was found): "".
    let failed = CommandResult::failure(
        CliError::new(2, "unknown_command", "Unknown command: x").detail("command", "x"),
    );
    assert_eq!(
        compact(envelope("/notatki", None, &failed)),
        r#"{"command":"","error":{"code":"unknown_command","details":{"command":"x"},"message":"Unknown command: x"},"ok":false,"vault":"/notatki","warnings":[]}"#
    );
    // Details are left out when empty; warnings come as they are.
    let mut with_warning = CommandResult::failure(CliError::new(3, "not_found", "No page"));
    with_warning.warnings.push(Value::Object(obj(&[
        ("code", Value::from("w")),
        ("message", Value::from("Uwaga")),
    ])));
    assert_eq!(
        compact(envelope("", calc, &with_warning)),
        r#"{"command":"calc","error":{"code":"not_found","message":"No page"},"ok":false,"vault":null,"warnings":[{"code":"w","message":"Uwaga"}]}"#
    );
    // A command with no value: null.
    assert_eq!(
        compact(envelope("", calc, &CommandResult::default())),
        r#"{"command":"calc","ok":true,"result":null,"vault":null,"warnings":[]}"#
    );
}

#[test]
fn text_for_people() {
    let value = Value::Object(obj(&[
        ("name", Value::from("Dom")),
        ("count", Value::from(2)),
        (
            "items",
            Value::Array(vec![
                Value::Object(obj(&[
                    ("ref", Value::from("Dom.md#L1@ab")),
                    ("text", Value::from("a \n  b")),
                    ("path", Value::from("Dom.md")),
                    ("line", Value::from(1)),
                ])),
                Value::from("x"),
            ]),
        ),
        ("none", Value::Array(Vec::new())),
        ("on", Value::from(true)),
        ("ratio", Value::from(2.5)),
        ("nothing", Value::Null),
    ]));
    let result = CommandResult {
        value,
        ..CommandResult::default()
    };
    assert_eq!(
        render_text(&result),
        "count: 2\nitems:\n  - Dom.md#L1@ab  a b\n  - x\nname: Dom\nnone: —\nnothing: —\non: yes\nratio: 2.5\n"
    );
    // Multi-line strings as a block; `text` as it is, with a final line feed.
    let block = CommandResult {
        value: Value::Object(obj(&[("content", Value::from("a\nb"))])),
        ..CommandResult::default()
    };
    assert_eq!(render_text(&block), "content:\na\nb\n");
    let text = CommandResult {
        text: "gotowe".to_owned(),
        ..CommandResult::default()
    };
    assert_eq!(render_text(&text), "gotowe\n");
    // An error with its details, and warnings after any result.
    let mut failed =
        CommandResult::failure(CliError::new(3, "not_found", "No page Dom").detail("ref", "Dom"));
    failed.warnings.push(Value::Object(obj(&[
        ("code", Value::from("w")),
        ("message", Value::from("Uwaga")),
    ])));
    assert_eq!(
        render_text(&failed),
        "error: No page Dom (not_found)\n  ref: Dom\nwarning: Uwaga\n"
    );
    // A task item shows its status first.
    let tasks = CommandResult {
        value: Value::Array(vec![Value::Object(obj(&[
            ("ref", Value::from("Dom.md#L3@00aa00aa")),
            ("text", Value::from("Kupić mleko")),
            (
                "task",
                Value::Object(obj(&[("status", Value::from("doing"))])),
            ),
            ("due", Value::from("2026-10-15")),
        ]))]),
        ..CommandResult::default()
    };
    assert_eq!(
        render_text(&tasks),
        "- [doing]  Dom.md#L3@00aa00aa  Kupić mleko\n"
    );
}

// ---- running

#[test]
fn version_in_json_and_in_text() {
    let (code, out) = cli(&["version"]);
    assert_eq!(code, 0);
    assert!(out.ends_with("\n}\n"), "indented, as Qt writes it: {out}");
    let doc = json(&out);
    assert!(doc.value("ok").to_bool());
    assert_eq!(doc.value("command").to_qstring(), "version");
    assert!(doc.value("vault").is_null());
    let result = doc.value("result").to_object();
    assert_eq!(
        result.value("version").to_qstring(),
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(result.value("mcpProtocol").to_qstring(), "2026-07-28");
    assert_eq!(result.value("mcpProtocols").to_array().len(), 5);
    assert!(!result.value("plugins").get("model").get("found").to_bool());
    // Compact: one line.
    let (_, one) = cli(&["version", "--compact"]);
    assert_eq!(one.matches('\n').count(), 1);
    assert!(one.starts_with("{\"command\":\"version\",\"ok\":true,\"result\":{"));
    // Text.
    let (code, text) = cli(&["--format", "text", "version"]);
    assert_eq!(code, 0);
    assert!(text.starts_with("brulion-cli "), "{text}");
    let (_, text) = cli(&["version", "--plugins", "--format=text"]);
    assert!(
        text.contains("\nthe model on the device: not in this build\n"),
        "{text}"
    );
    // --version is the same command.
    let (code, out) = cli(&["--version", "--compact"]);
    assert_eq!(code, 0);
    assert!(out.contains("\"command\":\"version\""));
}

#[test]
fn usage_errors_print_the_envelope_and_exit_2() {
    let (code, out) = cli(&["pagez"]);
    assert_eq!(code, 2);
    let doc = json(&out);
    assert!(!doc.value("ok").to_bool());
    assert_eq!(doc.value("command").to_qstring(), "");
    let error = doc.value("error").to_object();
    assert_eq!(error.value("code").to_qstring(), "unknown_command");
    assert_eq!(
        error.value("message").to_qstring(),
        "Unknown command: pagez (try: help)"
    );
    assert_eq!(error.value("details").get("command").to_qstring(), "pagez");
    // As text.
    let (code, out) = cli(&["--format", "text", "pagez"]);
    assert_eq!(code, 2);
    assert_eq!(
        out,
        "error: Unknown command: pagez (try: help) (unknown_command)\n  command: pagez\n"
    );
    let (code, _) = cli(&[]);
    assert_eq!(code, 2);
    // A command given with the wrong arguments: the command is named in the envelope.
    let (code, out) = cli(&["calc", "--bogus"]);
    assert_eq!(code, 2);
    assert_eq!(json(&out).value("command").to_qstring(), "calc");
}

#[test]
fn the_policy_comes_before_the_notebook() {
    // Destructive without --allow-destructive: refused (7) before a notebook is looked for.
    let (code, out) = cli(&[
        "page",
        "write",
        "Dom",
        "--content",
        "x",
        "--expect-hash",
        "h",
    ]);
    assert_eq!(code, 7);
    let error = json(&out).value("error").to_object();
    assert_eq!(error.value("code").to_qstring(), "destructive_refused");
    assert_eq!(
        error.value("message").to_qstring(),
        "page write replaces, moves or removes existing notes: run it with --allow-destructive"
    );
    let (code, out) = cli(&[
        "--read-only",
        "--allow-destructive",
        "page",
        "append",
        "Dom",
        "tekst",
    ]);
    assert_eq!(code, 7);
    let error = json(&out).value("error").to_object();
    assert_eq!(error.value("code").to_qstring(), "read_only");
    assert_eq!(
        error.value("message").to_qstring(),
        "page append writes notes: refused in read-only mode"
    );
    // Missing required arguments are usage errors, before the policy.
    let (code, out) = cli(&["page", "write", "Dom"]);
    assert_eq!(code, 2);
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "missing_argument"
    );
    // No notebook (and none in the environment): 5.
    let (code, out) = cli(&["task", "list"]);
    assert_eq!(code, 5);
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "no_vault"
    );
    // A notebook that is not there.
    let (code, out) = cli(&["task", "list", "--vault", "/nie/ma/takiego/folderu"]);
    assert_eq!(code, 5);
    let error = json(&out).value("error").to_object();
    assert_eq!(error.value("code").to_qstring(), "vault_missing");
    assert_eq!(error.value("details").get("source").to_qstring(), "option");
    // BRULION_VAULT names it too (the C++ reads the environment): a folder that exists; `acp serve`
    // without `--agent` refuses with `cannot_serve` (exit 5) and the envelope names the resolved
    // notebook.
    let dir = std::env::temp_dir();
    let dir_text = dir.to_string_lossy().trim_end_matches('/').to_owned();
    let env_dir = dir_text.clone();
    let ctx = Context::new().with_environment(Box::new(move |name| {
        (name == "BRULION_VAULT").then(|| env_dir.clone())
    }));
    let (code, out) = cli_with(ctx, &["acp", "serve"], "");
    assert_eq!(code, 5, "{out}");
    let doc = json(&out);
    assert_eq!(doc.value("error").get("code").to_qstring(), "cannot_serve");
    assert_eq!(doc.value("vault").to_qstring(), dir_text);
}

#[test]
fn every_registered_command_is_ported() {
    let all = commands();
    assert_eq!(all.len(), 187);
    for cmd in all {
        assert!(
            find_handler(cmd.def.id).is_some(),
            "command {} still falls through to not_ported",
            cmd.def.id
        );
    }
    assert!(find_handler("does.not.exist").is_none());
}

#[test]
fn help_through_run() {
    let calc = find_command("calc");
    let (code, out) = cli(&["calc", "--help"]);
    assert_eq!(code, 0);
    assert_eq!(out, help_text("brulion-cli", calc));
    let (code, out) = cli(&["help", "calc"]);
    assert_eq!(code, 0);
    assert_eq!(out, help_text("brulion-cli", calc));
    let (code, out) = cli(&["-h"]);
    assert_eq!(code, 0);
    assert_eq!(out, help_text("brulion-cli", None));
    let (code, out) = cli(&["help", "nope"]);
    assert_eq!(code, 2);
    assert_eq!(
        json(&out).value("error").get("message").to_qstring(),
        "Unknown command: nope"
    );
    // help --json: every command, or one.
    let (code, out) = cli(&["help", "--json"]);
    assert_eq!(code, 0);
    let result = json(&out).value("result").to_object();
    assert_eq!(result.value("program").to_qstring(), "brulion-cli");
    assert_eq!(result.value("commands").to_array().len(), commands().len());
    let (_, out) = cli(&["help", "task", "add", "--json"]);
    let list = json(&out).value("result").get("commands").to_array();
    assert_eq!(list.len(), 1);
    let c = list[0].to_object();
    assert_eq!(c.value("id").to_qstring(), "task.add");
    assert_eq!(c.value("command").to_qstring(), "task add");
    assert_eq!(c.value("mcpTool").to_qstring(), "brulion_task_add");
    assert!(c.value("writes").to_bool());
    let args = c.value("args").to_array();
    assert_eq!(args[0].get("name").to_qstring(), "text");
    assert_eq!(args[0].get("type").to_qstring(), "text");
    assert!(args[0].get("stdin").to_bool());
    assert_eq!(args[1].get("option").to_qstring(), "--due");
    // The alias of a command names its target.
    let (_, out) = cli(&["help", "task", "done", "--json"]);
    let c = json(&out).value("result").get("commands").at(0).to_object();
    assert_eq!(c.value("aliasOf").to_qstring(), "task.set");
    assert_eq!(c.value("mcpTool").to_qstring(), "");
}

#[test]
fn schema_and_completion_through_run() {
    let (code, out) = cli(&["schema", "task", "add"]);
    assert_eq!(code, 0);
    let s = json(&out).value("result").to_object();
    assert_eq!(s.value("title").to_qstring(), "task add");
    assert_eq!(
        s.value("$schema").to_qstring(),
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert!(s.value("properties").get("due").is_object());
    assert_eq!(s.value("required").to_array().len(), 1);
    let (code, out) = cli(&["schema"]);
    assert_eq!(code, 0);
    assert_eq!(
        json(&out).value("result").get("commands").to_object().len(),
        commands().len()
    );
    let (code, out) = cli(&["schema", "nope"]);
    assert_eq!(code, 2);
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "unknown_command"
    );
    // A completion script is printed raw, whatever the format.
    let (code, out) = cli(&["completion", "bash"]);
    assert_eq!(code, 0);
    assert!(
        out.starts_with("# bash completion for brulion-cli (source it,"),
        "{out}"
    );
    let (code, out) = cli(&["completion", "elvish"]);
    assert_eq!(code, 2, "an enum value that is none of the shells: {out}");
}

#[test]
fn date_parse_through_run() {
    let (code, out) = cli(&[
        "date",
        "parse",
        "jutro o 9",
        "--now",
        "2026-10-14 10:30",
        "--lang",
        "pl",
    ]);
    assert_eq!(code, 0, "{out}");
    let r = json(&out).value("result").to_object();
    assert!(r.value("found").to_bool());
    assert_eq!(r.value("date").to_qstring(), "2026-10-15");
    assert_eq!(r.value("time").to_qstring(), "09:00");
    assert_eq!(r.value("spec").to_qstring(), "2026-10-15 09:00");
    assert_eq!(r.value("iso").to_qstring(), "2026-10-15T09:00");
    assert!(!r.value("past").to_bool());
    assert_eq!(r.value("rest").to_qstring(), "");
    assert_eq!(r.value("matched").get("start").to_int(), 0);
    // The phrase inside a sentence: the positions are UTF-16 units of the text, the rest is what
    // is left.
    let (code, out) = cli(&[
        "date",
        "parse",
        "Żółw wczoraj",
        "--now",
        "2026-10-14 10:30",
        "--lang",
        "pl",
    ]);
    assert_eq!(code, 0, "{out}");
    let r = json(&out).value("result").to_object();
    assert_eq!(r.value("date").to_qstring(), "2026-10-13");
    assert_eq!(r.value("time").to_qstring(), "");
    assert_eq!(r.value("iso").to_qstring(), "2026-10-13");
    assert!(r.value("past").to_bool());
    assert_eq!(r.value("matched").get("text").to_qstring(), "wczoraj");
    assert_eq!(r.value("matched").get("start").to_int(), 5);
    assert_eq!(r.value("matched").get("length").to_int(), 7);
    assert_eq!(r.value("rest").to_qstring(), "Żółw");
    // No date: exit 6 with what was asked.
    let (code, out) = cli(&["date", "parse", "kiedyś tam", "--now", "2026-10-14 10:30"]);
    assert_eq!(code, 6, "{out}");
    let e = json(&out).value("error").to_object();
    assert_eq!(e.value("code").to_qstring(), "date_not_understood");
    assert_eq!(e.value("message").to_qstring(), "No date in: kiedyś tam");
    assert!(!e.value("details").get("found").to_bool());
}

#[test]
fn calc_through_run() {
    let (code, out) = cli(&["calc", "2+2"]);
    assert_eq!(code, 0, "{out}");
    let r = json(&out).value("result").to_object();
    assert_eq!(r.value("value").to_qstring(), "4");
    let lines = r.value("lines").to_array();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].get("line").to_int(), 0);
    assert_eq!(lines[0].get("input").to_qstring(), "2+2");
    assert_eq!(lines[0].get("value").to_qstring(), "4");
    // Text: the line and its value.
    let (_, text) = cli(&["--format", "text", "calc", "2+2"]);
    assert_eq!(text, "2+2  =  4\n");
    // Standard input with --stdin; several lines share their variables.
    let mut ctx = context();
    ctx.set_stdin("ilość = 3\nilość * 2\n");
    let (code, out) = cli_with(ctx, &["calc", "--stdin", "--compact"], "");
    assert_eq!(code, 0, "{out}");
    let r = json(&out).value("result").to_object();
    assert_eq!(r.value("value").to_qstring(), "6");
    assert_eq!(r.value("lines").to_array().len(), 2);
    assert_eq!(r.value("lines").at(0).get("assigned").to_qstring(), "ilość");
    // Nothing to calculate.
    let mut ctx = context();
    ctx.set_stdin("  \n");
    let (code, out) = cli_with(ctx, &["calc", "--stdin"], "");
    assert_eq!(code, 2);
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "text_required"
    );
    // A calculation with an error: 6, with the lines in the details.
    let (code, out) = cli(&["calc", "2+"]);
    assert_eq!(code, 6, "{out}");
    let e = json(&out).value("error").to_object();
    assert_eq!(e.value("code").to_qstring(), "calc_error");
    assert!(
        !e.value("details")
            .get("lines")
            .at(0)
            .get("error")
            .to_qstring()
            .is_empty()
    );
}

#[test]
fn init_creates_a_folder() {
    let dir = std::env::temp_dir().join(format!("brulion-cli-init-{}", std::process::id()));
    let path = dir.to_string_lossy().into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    // A dry run creates nothing.
    let (code, out) = cli(&["init", &path, "--dry-run"]);
    assert_eq!(code, 0, "{out}");
    let r = json(&out).value("result").to_object();
    assert!(!r.value("created").to_bool() && r.value("dryRun").to_bool());
    assert!(!dir.exists());
    let (code, out) = cli(&["init", &path]);
    assert_eq!(code, 0, "{out}");
    assert!(json(&out).value("result").get("created").to_bool());
    assert!(dir.is_dir());
    let (_, out) = cli(&["init", &path]);
    assert!(!json(&out).value("result").get("created").to_bool());
    // A file is no folder.
    let file = dir.join("plik.txt");
    std::fs::write(&file, "x").expect("a file");
    let (code, out) = cli(&["init", &file.to_string_lossy()]);
    assert_eq!(code, 2);
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "not_a_folder"
    );
    // --read-only refuses it: init writes.
    let (code, _) = cli(&["init", &path, "--read-only"]);
    assert_eq!(code, 7);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_language_of_messages() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
        }
    };
    assert_eq!(message_language(&env(&[])), "en");
    assert_eq!(message_language(&env(&[("LANG", "pl_PL.UTF-8")])), "pl");
    assert_eq!(message_language(&env(&[("LANG", "de_DE.UTF-8")])), "de");
    assert_eq!(message_language(&env(&[("LANG", "C")])), "en");
    assert_eq!(message_language(&env(&[("LANG", "POSIX")])), "en");
    // A language the app does not speak goes on to the next; LANGUAGE comes first.
    assert_eq!(
        message_language(&env(&[("LANGUAGE", "fr:pl"), ("LANG", "en_US.UTF-8")])),
        "pl"
    );
    assert_eq!(
        message_language(&env(&[("LC_ALL", "pl_PL"), ("LANG", "de_DE")])),
        "pl"
    );
    assert_eq!(message_language(&env(&[("LANG", "fr_FR.UTF-8")])), "en");
}

// ---- the MCP server

fn mcp(policy: &McpPolicy, lines: &[&str]) -> Vec<Object> {
    let mut input = Cursor::new(lines.join("\n").into_bytes());
    let mut out: Vec<u8> = Vec::new();
    let mut ctx = context();
    assert_eq!(serve(&mut ctx, policy, &mut input, &mut out), 0);
    String::from_utf8(out)
        .expect("UTF-8")
        .lines()
        .map(json)
        .collect()
}

#[test]
fn mcp_handshake_and_tools() {
    let policy = McpPolicy::default();
    let answers = mcp(
        &policy,
        &[
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "",
            r#"{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
        ],
    );
    assert_eq!(
        answers.len(),
        4,
        "a notification and a blank line are not answered"
    );
    let first = &answers[0];
    assert_eq!(first.value("jsonrpc").to_qstring(), "2.0");
    assert_eq!(first.value("id").to_int(), 1);
    let result = first.value("result").to_object();
    assert_eq!(result.value("protocolVersion").to_qstring(), "2024-11-05");
    assert_eq!(
        result.value("serverInfo").get("name").to_qstring(),
        "brulion"
    );
    assert_eq!(
        result.value("serverInfo").get("title").to_qstring(),
        "Brulion notes"
    );
    assert!(
        result
            .value("capabilities")
            .get("tools")
            .get("listChanged")
            .is_bool()
    );
    assert!(
        result
            .value("instructions")
            .to_qstring()
            .starts_with("Tools read and change the Brulion notebook (Markdown files). Results are the JSON envelopes of brulion-cli")
    );
    // An unknown version is answered with the newest of the handshake protocol; a string id stays.
    assert_eq!(answers[1].value("id").to_qstring(), "a");
    assert_eq!(
        answers[1]
            .value("result")
            .get("protocolVersion")
            .to_qstring(),
        "2025-11-25"
    );
    assert_eq!(answers[2].value("result").to_object().len(), 0);
    // tools/list: what the policy offers, each with its schema and annotations.
    let tools = answers[3].value("result").get("tools").to_array();
    let expected = commands().iter().filter(|c| offered(c, &policy)).count();
    assert_eq!(tools.len(), expected);
    let names: Vec<String> = tools.iter().map(|t| t.get("name").to_qstring()).collect();
    assert!(names.contains(&"brulion_calc".to_owned()));
    assert!(names.contains(&"brulion_page_append".to_owned()));
    assert!(
        !names.contains(&"brulion_page_write".to_owned()),
        "destructive"
    );
    assert!(!names.contains(&"brulion_task_done".to_owned()), "an alias");
    assert!(
        !names.iter().any(|n| n.starts_with("brulion_app_state")),
        "needs --app-control"
    );
    let calc = tools
        .iter()
        .find(|t| t.get("name").as_str() == Some("brulion_calc"))
        .expect("calc")
        .to_object();
    assert_eq!(calc.value("title").to_qstring(), "calc");
    assert!(calc.value("annotations").get("readOnlyHint").to_bool());
    assert!(!calc.value("annotations").get("destructiveHint").to_bool());
    assert!(!calc.value("annotations").get("openWorldHint").to_bool());
    assert_eq!(calc.value("inputSchema").get("type").to_qstring(), "object");
    // A tool that writes has MCP's own dryRun.
    let append = tools
        .iter()
        .find(|t| t.get("name").as_str() == Some("brulion_page_append"))
        .expect("page append")
        .to_object();
    assert!(
        append
            .value("inputSchema")
            .get("properties")
            .get("dryRun")
            .is_object()
    );
    assert!(!append.value("annotations").get("readOnlyHint").to_bool());
    assert!(
        append
            .value("description")
            .to_qstring()
            .starts_with("Append a block to a page (a daily note")
    );
}

#[test]
fn mcp_policies() {
    let read_only = McpPolicy {
        read_only: true,
        ..McpPolicy::default()
    };
    let destructive = McpPolicy {
        allow_destructive: true,
        ..McpPolicy::default()
    };
    let control = McpPolicy {
        app_control: true,
        ..McpPolicy::default()
    };
    let chat = McpPolicy {
        app_chat: true,
        ..McpPolicy::default()
    };
    let no_notes = McpPolicy {
        no_notes: true,
        app_chat: true,
        ..McpPolicy::default()
    };
    let remote = McpPolicy {
        remote: true,
        app_control: true,
        ..McpPolicy::default()
    };
    let offers =
        |policy: &McpPolicy, id: &str| offered(find_command(id).expect("a command"), policy);
    assert!(offers(&McpPolicy::default(), "page.append"));
    assert!(!offers(&read_only, "page.append"));
    assert!(offers(&read_only, "page.read"));
    assert!(!offers(&McpPolicy::default(), "page.write"));
    assert!(offers(&destructive, "page.write"));
    assert!(!offers(&read_only, "page.write"));
    // The app's own tools need --app-control; its chat's also --app-chat.
    assert!(!offers(&McpPolicy::default(), "app.state"));
    assert!(offers(&control, "app.state"));
    assert!(!offers(&chat, "app.state"));
    assert!(offers(&chat, "app.chat.list"));
    assert!(offers(&control, "app.chat.list"));
    // No notebook tools: only the app's.
    assert!(!offers(&no_notes, "page.read"));
    assert!(offers(&no_notes, "app.chat.list"));
    // Over the network: nothing of this computer's app.
    assert!(!offers(&remote, "app.state"));
    assert!(offers(&remote, "page.read"));
    // The instructions say so.
    let answers = mcp(
        &read_only,
        &[r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#],
    );
    assert!(
        answers[0]
            .value("result")
            .get("instructions")
            .to_qstring()
            .ends_with(" This server is read-only.")
    );
    let answers = mcp(
        &control,
        &[r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#],
    );
    let text = answers[0].value("result").get("instructions").to_qstring();
    assert!(text.contains("drive the Brulion window running on this desktop"));
    assert!(text.contains("brulion_app_chat_request_secret"));
    assert!(text.contains("returns a file only this user can read"));
    // Another device: its name is quoted.
    let tunnelled = McpPolicy {
        app_control: true,
        tunnelled: true,
        app_device: "Telefon".to_owned(),
        ..McpPolicy::default()
    };
    let answers = mcp(
        &tunnelled,
        &[r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#],
    );
    let text = answers[0].value("result").get("instructions").to_qstring();
    assert!(text.contains("on the user's device \"Telefon\" (a phone or another computer"));
    assert!(text.contains("returns the value itself"));
}

#[test]
fn mcp_tool_calls() {
    let policy = McpPolicy::default();
    let answers = mcp(
        &policy,
        &[
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"brulion_calc","arguments":{"expression":"2+2"}}}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"brulion_nope"}}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"brulion_calc","arguments":[1]}}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"brulion_page_append","arguments":{"dryRun":"yes"}}}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"brulion_search","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"brulion_page_write"}}"#,
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"brulion_version"}}"#,
        ],
    );
    assert_eq!(answers.len(), 7);
    // A tool's result: the envelope as text and as structured content.
    let result = answers[0].value("result").to_object();
    assert!(!result.value("isError").to_bool());
    let structured = result.value("structuredContent").to_object();
    assert!(structured.value("ok").to_bool());
    assert_eq!(structured.value("command").to_qstring(), "calc");
    assert_eq!(structured.value("result").get("value").to_qstring(), "4");
    let content = result.value("content").to_array();
    assert_eq!(content.len(), 1);
    assert_eq!(content[0].get("type").to_qstring(), "text");
    assert_eq!(
        content[0].get("text").to_qstring(),
        compact(structured.clone())
    );
    // An unknown tool, arguments of the wrong type: protocol errors (invalid params).
    let e = answers[1].value("error").to_object();
    assert_eq!(e.value("code").to_int(), -32602);
    assert_eq!(
        e.value("message").to_qstring(),
        "Unknown tool: brulion_nope"
    );
    let e = answers[2].value("error").to_object();
    assert_eq!(e.value("code").to_int(), -32602);
    assert_eq!(
        e.value("message").to_qstring(),
        "arguments must be an object"
    );
    // dryRun that is no boolean: refused as a tool's own error.
    let result = answers[3].value("result").to_object();
    assert!(result.value("isError").to_bool());
    let e = result.value("structuredContent").get("error").to_object();
    assert_eq!(e.value("code").to_qstring(), "bad_argument");
    assert_eq!(
        e.value("message").to_qstring(),
        "dryRun must be true or false"
    );
    // A tool's usage error is its result's error, not a protocol one.
    let result = answers[4].value("result").to_object();
    assert!(result.value("isError").to_bool());
    assert_eq!(
        result
            .value("structuredContent")
            .get("error")
            .get("code")
            .to_qstring(),
        "missing_argument"
    );
    // A destructive tool the policy does not offer is unknown.
    assert_eq!(
        answers[5].value("error").get("message").to_qstring(),
        "Unknown tool: brulion_page_write"
    );
    // The version tool: the same envelope as the command line's.
    let version = answers[6]
        .value("result")
        .get("structuredContent")
        .to_object();
    assert_eq!(
        version.value("result").get("mcpProtocol").to_qstring(),
        mcp_protocol_version()
    );
    assert_eq!(
        version.value("result").get("mcpProtocols").to_array().len(),
        mcp_protocol_versions().len()
    );
}

#[test]
fn mcp_errors_of_the_protocol() {
    let policy = McpPolicy::default();
    let answers = mcp(
        &policy,
        &[
            "{",
            "[1,2]",
            r#"{"id":1}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"nope/nothing"}"#,
            r#"{"jsonrpc":"2.0","id":3,"result":{}}"#,
            r#"{"jsonrpc":"2.0","method":"nope/nothing"}"#,
        ],
    );
    assert_eq!(
        answers.len(),
        4,
        "a response and a notification are not answered"
    );
    let e = answers[0].value("error").to_object();
    assert_eq!(e.value("code").to_int(), -32700);
    assert!(e.value("message").to_qstring().starts_with("Parse error: "));
    assert!(answers[0].value("id").is_null());
    assert_eq!(answers[1].value("error").get("code").to_int(), -32600);
    assert_eq!(
        answers[1].value("error").get("message").to_qstring(),
        "Expected one JSON-RPC request object"
    );
    assert_eq!(answers[2].value("error").get("code").to_int(), -32600);
    assert_eq!(
        answers[2].value("error").get("message").to_qstring(),
        "Not a JSON-RPC 2.0 request"
    );
    assert_eq!(answers[3].value("error").get("code").to_int(), -32601);
    assert_eq!(
        answers[3].value("error").get("message").to_qstring(),
        "Method not found: nope/nothing"
    );
    assert_eq!(answers[3].value("id").to_int(), 2);
}

#[test]
fn mcp_per_request_protocol() {
    let policy = McpPolicy::default();
    let mut ctx = context();
    let mut dispatcher = McpDispatcher::new(&mut ctx);
    let mut ask = |line: &str| -> brulion_cli::mcp::Outcome {
        let request = json(line);
        dispatcher.handle(&request, &policy)
    };
    let meta = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}"#;
    let discover = ask(&format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{{{meta}}}}}"#
    ));
    assert!(discover.modern);
    assert_eq!(discover.http_status, 200);
    let result = discover
        .response
        .expect("an answer")
        .value("result")
        .to_object();
    assert_eq!(result.value("resultType").to_qstring(), "complete");
    assert_eq!(result.value("supportedVersions").to_array().len(), 1);
    assert_eq!(result.value("ttlMs").to_int(), 300_000);
    assert_eq!(result.value("cacheScope").to_qstring(), "private");
    assert_eq!(
        result
            .value("_meta")
            .get("io.modelcontextprotocol/serverInfo")
            .get("name")
            .to_qstring(),
        "brulion"
    );
    let list = ask(&format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{{{meta}}}}}"#
    ));
    let result = list
        .response
        .expect("an answer")
        .value("result")
        .to_object();
    assert!(!result.value("tools").to_array().is_empty());
    assert_eq!(result.value("resultType").to_qstring(), "complete");
    let call = ask(&format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{{meta},"name":"brulion_calc","arguments":{{"expression":"1+1"}}}}}}"#
    ));
    let result = call
        .response
        .expect("an answer")
        .value("result")
        .to_object();
    assert_eq!(
        result
            .value("structuredContent")
            .get("result")
            .get("value")
            .to_qstring(),
        "2"
    );
    assert_eq!(result.value("resultType").to_qstring(), "complete");
    let ping = ask(&format!(
        r#"{{"jsonrpc":"2.0","id":4,"method":"ping","params":{{{meta}}}}}"#
    ));
    assert_eq!(
        ping.response
            .expect("an answer")
            .value("result")
            .get("resultType")
            .to_qstring(),
        "complete"
    );
    let unknown = ask(&format!(
        r#"{{"jsonrpc":"2.0","id":5,"method":"nope","params":{{{meta}}}}}"#
    ));
    assert_eq!(unknown.http_status, 404);
    // A version it does not speak, and no capabilities: 400 with what is supported.
    let old = ask(
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2030-01-01"}}}"#,
    );
    assert_eq!(old.http_status, 400);
    let e = old.response.expect("an answer").value("error").to_object();
    assert_eq!(e.value("code").to_int(), -32022);
    assert_eq!(e.value("data").get("requested").to_qstring(), "2030-01-01");
    assert_eq!(e.value("data").get("supported").to_array().len(), 5);
    let bare = ask(
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
    );
    assert_eq!(bare.http_status, 400);
    let e = bare.response.expect("an answer").value("error").to_object();
    assert_eq!(e.value("code").to_int(), -32602);
    assert_eq!(
        e.value("message").to_qstring(),
        "io.modelcontextprotocol/clientCapabilities is required in _meta"
    );
    // A notification of the per-request protocol is not answered.
    let note = ask(&format!(
        r#"{{"jsonrpc":"2.0","method":"notifications/x","params":{{{meta}}}}}"#
    ));
    assert!(note.response.is_none());
    // `handle_line` is what the transport calls for a line.
    let direct = handle_line(
        &mut dispatcher,
        &policy,
        br#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#,
    )
    .expect("an answer");
    assert_eq!(direct.value("id").to_int(), 9);
}
