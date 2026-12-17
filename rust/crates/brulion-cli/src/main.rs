//! `brulion-cli-rs`: the Rust brulion-cli (docs/RUST.md, Phase 6). The C++ `brulion-cli` stays
//! the shipped binary until every command is ported; this one runs the same command line.

use std::io::{IsTerminal, Write};

use brulion_cli::http_driver::default_driver as default_http_driver;
use brulion_cli::{Context, Streams, run};

fn main() {
    // Arguments are UTF-8 whatever the locale (LANG=C must not mangle "żółw").
    let argv: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    // Not `stdin().lock()`: a command that reads standard input (`--stdin`) does it through
    // `std::io::stdin()` itself (Context's default source), and a lock held here would be
    // waited on forever by that read. A `BufReader` over the handle locks per read.
    let mut stdin = std::io::BufReader::new(std::io::stdin());
    let mut stdout = std::io::stdout();
    let mut stderr = std::io::stderr();
    let stdout_is_terminal = stdout.is_terminal();
    let stderr_is_terminal = stderr.is_terminal();
    // The shipped binary talks to the network itself (`publish run` to GitHub, WebDAV and
    // Nextcloud, `import --from todoist|airtable`); `Context::new()` alone stays offline.
    let context = Context::new().with_http(default_http_driver());
    let code = {
        let mut streams = Streams {
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            stdout_is_terminal,
            stderr_is_terminal,
        };
        run(&argv, context, &mut streams)
    };
    let _ = stdout.flush();
    std::process::exit(code);
}
