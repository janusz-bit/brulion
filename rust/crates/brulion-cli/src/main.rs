//! `brulion-cli-rs`: the Rust brulion-cli (docs/RUST.md, Phase 6). The C++ `brulion-cli` stays
//! the shipped binary until every command is ported; this one runs the same command line.

use std::io::{IsTerminal, Write};

use brulion_cli::{Context, Streams, run};

fn main() {
    // Arguments are UTF-8 whatever the locale (LANG=C must not mangle "żółw").
    let argv: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let stdin = std::io::stdin();
    let mut stdin = stdin.lock();
    let mut stdout = std::io::stdout();
    let mut stderr = std::io::stderr();
    let stdout_is_terminal = stdout.is_terminal();
    let stderr_is_terminal = stderr.is_terminal();
    let code = {
        let mut streams = Streams {
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            stdout_is_terminal,
            stderr_is_terminal,
        };
        run(&argv, Context::new(), &mut streams)
    };
    let _ = stdout.flush();
    std::process::exit(code);
}
