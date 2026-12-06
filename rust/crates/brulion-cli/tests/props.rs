//! Property tests (docs/RUST.md "Tests": `proptest` for the parsers): whatever is typed or sent,
//! the command line's parser, the argument check, the terminal's safe text, the diff, the
//! envelope and the MCP server's line handler never panic and keep their promises.

use brulion_cli::Context;
use brulion_cli::args::{check_arguments, parse_arguments};
use brulion_cli::mcp::{McpDispatcher, McpPolicy, handle_line};
use brulion_cli::output::{envelope, for_terminal, render_text, unified_diff};
use brulion_cli::types::{CliError, CommandResult};
use brulion_qtjson::{JsonFormat, Value, parse, to_json};
use proptest::prelude::*;

/// A word of a command line: a command's word, an option, `--`, a lone dash, text with Polish
/// letters and `=`.
fn word() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z]{1,8}",
        prop::sample::select(vec![
            "page",
            "read",
            "task",
            "add",
            "journal",
            "week",
            "app",
            "click",
            "help",
            "version",
            "calc",
            "capture",
            "search",
            "--vault",
            "--format",
            "--now",
            "--lang",
            "--profile",
            "--stdin",
            "--compact",
            "--limit",
            "--blocks",
            "--help",
            "-h",
            "-v",
            "--",
            "-",
            "--version",
            "--sort",
        ])
        .prop_map(str::to_owned),
        "--?[a-z-]{0,10}(=[a-z0-9]{0,5})?",
        "[a-zA-Zżółćęąśźń0-9 .,/=:-]{0,12}",
    ]
}

/// Text with every kind of character: controls, C1 controls, Latin-1, anything.
fn text_with_controls() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            (0u32..0xa1).prop_map(|u| char::from_u32(u).unwrap_or(' ')),
            any::<char>(),
        ],
        0..40,
    )
    .prop_map(|chars| chars.into_iter().collect::<String>())
}

proptest! {
    /// A parse that succeeds names a command (unless it is a request for help); one that fails
    /// is a usage error (exit 2); and what it parsed passes — or fails in a usual way — the
    /// argument check.
    #[test]
    fn the_parser_keeps_its_promises(words in prop::collection::vec(word(), 0..9)) {
        let inv = parse_arguments(&words);
        match &inv.error {
            Some(error) => prop_assert_eq!(error.exit, 2),
            None => prop_assert!(inv.command.is_some() || inv.globals.help),
        }
        if let (None, Some(command)) = (&inv.error, inv.command)
            && !inv.globals.help
        {
            match check_arguments(command, &inv.args) {
                Ok(_) => {}
                Err(error) => prop_assert!(
                    error.code == "bad_argument" || error.code == "missing_argument",
                    "{}",
                    error.code
                ),
            }
        }
    }

    /// What a terminal is shown holds no control character that moves the cursor, and showing it
    /// again changes nothing.
    #[test]
    fn terminal_text_is_safe_and_stable(text in text_with_controls()) {
        let shown = for_terminal(&text);
        prop_assert_eq!(for_terminal(&shown), shown.clone());
        let chars: Vec<char> = shown.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            let u = c as u32;
            let allowed = c == '\n'
                || c == '\t'
                || (c == '\r' && chars.get(i + 1) == Some(&'\n'))
                || (u >= 0x20 && !(0x7f..0xa0).contains(&u));
            prop_assert!(allowed, "{:x}", u);
        }
    }

    /// A text against itself has no diff; against another it has hunks that start where a diff
    /// does.
    #[test]
    fn diffs(a in "[a-c\n]{0,24}", b in "[a-c\n]{0,24}") {
        prop_assert_eq!(unified_diff(&a, &a, "x.md", ""), "");
        let d = unified_diff(&a, &b, "x.md", "");
        prop_assert!(d.is_empty() || d.starts_with("--- a/x.md\n+++ b/x.md\n@@ -"));
    }

    /// The envelope of any error reads back as it was written, in both layouts.
    #[test]
    fn envelopes_read_back(code in "\\PC{0,12}", message in "\\PC{0,30}", vault in "\\PC{0,12}") {
        let result = CommandResult::failure(CliError::new(2, &code, message.clone()));
        let doc = Value::Object(envelope(&vault, None, &result));
        for format in [JsonFormat::Compact, JsonFormat::Indented] {
            let back = parse(to_json(&doc, format).as_bytes());
            prop_assert_eq!(back, Ok(doc.clone()));
        }
        let text = render_text(&result);
        prop_assert!(text.starts_with("error: "));
    }

    /// Whatever arrives on the MCP server's input is answered with a JSON-RPC object or not at
    /// all, never a panic.
    #[test]
    fn mcp_lines(bytes in prop::collection::vec(any::<u8>(), 0..120)) {
        let mut ctx = Context::new().with_environment(Box::new(|_| None));
        let mut dispatcher = McpDispatcher::new(&mut ctx);
        if let Some(answer) = handle_line(&mut dispatcher, &McpPolicy::default(), &bytes) {
            prop_assert_eq!(answer.value("jsonrpc").to_qstring(), "2.0");
            prop_assert!(answer.contains_key("result") || answer.contains_key("error"));
        }
    }

    /// The same for what is nearly a request.
    #[test]
    fn mcp_requests(
        id in prop_oneof![Just("1".to_owned()), Just("\"a\"".to_owned()), Just("null".to_owned())],
        method in prop::sample::select(vec![
            "initialize", "ping", "tools/list", "tools/call", "server/discover", "nope",
            "notifications/initialized",
        ]),
        params in prop::sample::select(vec![
            "{}", "[]", "null", "1", "{\"name\":\"brulion_calc\"}",
            "{\"name\":\"brulion_calc\",\"arguments\":{\"expression\":\"1+1\"}}",
            "{\"name\":\"brulion_calc\",\"arguments\":1}",
            "{\"_meta\":{\"io.modelcontextprotocol/protocolVersion\":\"2026-07-28\"}}",
            "{\"_meta\":{\"io.modelcontextprotocol/protocolVersion\":1}}",
        ]),
    ) {
        let line = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"{method}\",\"params\":{params}}}"
        );
        let mut ctx = Context::new().with_environment(Box::new(|_| None));
        let mut dispatcher = McpDispatcher::new(&mut ctx);
        let answer = handle_line(&mut dispatcher, &McpPolicy::default(), line.as_bytes());
        if let Some(answer) = answer {
            prop_assert!(answer.contains_key("result") || answer.contains_key("error"));
        } else {
            prop_assert!(method.starts_with("notifications/") || !line.contains("\"id\""));
        }
    }
}
