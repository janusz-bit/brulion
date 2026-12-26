#![forbid(unsafe_code)]
//! `brulion-rpc-tsgen [--all | --contracts] [--check] [<path>]`:
//!
//! * Default: writes `web/src/rpc/protocol.generated.ts` (or `<path>`) from `brulion-app-shell`'s
//!   Rust types.
//! * `--contracts`: writes the language-neutral native-UI contracts (`contracts/rpc-contract.v1.json`,
//!   `contracts/design-tokens.v1.json`, `contracts/brulion_ffi.h`).
//! * `--all`: writes both `web/src/rpc/protocol.generated.ts` and all `contracts/*` files.
//! * `--check`: compares without writing and exits 1 when any target file differs.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use brulion_rpc_tsgen::{
    C_HEADER_PATH, DESIGN_TOKENS_JSON_PATH, OUTPUT_PATH, REGENERATE_ALL_COMMAND,
    REGENERATE_COMMAND, RPC_CONTRACT_JSON_PATH, generate, generate_c_header,
    generate_design_tokens_json, generate_rpc_contract_json,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    TsOnly,
    ContractsOnly,
    All,
}

fn check_or_write(
    path: &Path,
    generated: &str,
    check: bool,
    regen_hint: &str,
) -> Result<(), String> {
    if check {
        let current = std::fs::read_to_string(path).unwrap_or_default();
        if current == generated {
            return Ok(());
        }
        return Err(format!(
            "{} differs from the Rust types; regenerate it with {regen_hint}",
            path.display()
        ));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(path, generated).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(())
}

fn main() -> ExitCode {
    let mut check = false;
    let mut mode = Mode::TsOnly;
    let mut custom_path: Option<PathBuf> = None;

    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--check" => check = true,
            "--all" => mode = Mode::All,
            "--contracts" => mode = Mode::ContractsOnly,
            "-h" | "--help" => {
                println!(
                    "usage: brulion-rpc-tsgen [--all | --contracts] [--check] [<path>] (default: {OUTPUT_PATH})"
                );
                return ExitCode::SUCCESS;
            }
            other if other.starts_with('-') => {
                eprintln!("unknown option: {other}");
                return ExitCode::FAILURE;
            }
            other => custom_path = Some(PathBuf::from(other)),
        }
    }

    if custom_path.is_some() && mode != Mode::TsOnly {
        eprintln!("custom <path> cannot be combined with --all or --contracts");
        return ExitCode::FAILURE;
    }

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");

    let targets: Vec<(PathBuf, String, &str)> = match mode {
        Mode::TsOnly => {
            let path = custom_path.unwrap_or_else(|| repo_root.join(OUTPUT_PATH));
            vec![(path, generate(), REGENERATE_COMMAND)]
        }
        Mode::ContractsOnly => vec![
            (
                repo_root.join(RPC_CONTRACT_JSON_PATH),
                generate_rpc_contract_json(),
                REGENERATE_ALL_COMMAND,
            ),
            (
                repo_root.join(DESIGN_TOKENS_JSON_PATH),
                generate_design_tokens_json(),
                REGENERATE_ALL_COMMAND,
            ),
            (
                repo_root.join(C_HEADER_PATH),
                generate_c_header(),
                REGENERATE_ALL_COMMAND,
            ),
        ],
        Mode::All => vec![
            (
                repo_root.join(OUTPUT_PATH),
                generate(),
                REGENERATE_ALL_COMMAND,
            ),
            (
                repo_root.join(RPC_CONTRACT_JSON_PATH),
                generate_rpc_contract_json(),
                REGENERATE_ALL_COMMAND,
            ),
            (
                repo_root.join(DESIGN_TOKENS_JSON_PATH),
                generate_design_tokens_json(),
                REGENERATE_ALL_COMMAND,
            ),
            (
                repo_root.join(C_HEADER_PATH),
                generate_c_header(),
                REGENERATE_ALL_COMMAND,
            ),
        ],
    };

    let mut failed = false;
    for (path, content, hint) in targets {
        if let Err(msg) = check_or_write(&path, &content, check, hint) {
            eprintln!("{msg}");
            failed = true;
        }
    }

    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
