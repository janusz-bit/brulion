#![forbid(unsafe_code)]
//! `brulion-rpc-tsgen [--check] [<path>]`: writes `web/src/rpc/protocol.generated.ts` (or
//! `<path>`) from the Rust types; with `--check`, only compares and exits 1 when it differs.

use std::path::PathBuf;
use std::process::ExitCode;

use brulion_rpc_tsgen::{OUTPUT_PATH, REGENERATE_COMMAND, generate};

fn main() -> ExitCode {
    let mut check = false;
    let mut path: Option<PathBuf> = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--check" => check = true,
            "-h" | "--help" => {
                println!("usage: brulion-rpc-tsgen [--check] [<path>] (default: {OUTPUT_PATH})");
                return ExitCode::SUCCESS;
            }
            other => path = Some(PathBuf::from(other)),
        }
    }
    let path = path.unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .join(OUTPUT_PATH)
    });
    let generated = generate();
    if check {
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        if current == generated {
            return ExitCode::SUCCESS;
        }
        eprintln!(
            "{} differs from the Rust types; regenerate it with {REGENERATE_COMMAND}",
            path.display()
        );
        return ExitCode::FAILURE;
    }
    if let Err(e) = std::fs::write(&path, generated) {
        eprintln!("cannot write {}: {e}", path.display());
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
