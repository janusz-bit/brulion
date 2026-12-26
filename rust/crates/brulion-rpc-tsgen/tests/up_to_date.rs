//! The committed `web/src/rpc/protocol.generated.ts` and `contracts/*` match what the Rust types
//! produce.

use std::path::Path;

use brulion_rpc_tsgen::{
    C_HEADER_PATH, DESIGN_TOKENS_JSON_PATH, OUTPUT_PATH, REGENERATE_ALL_COMMAND,
    REGENERATE_COMMAND, RPC_CONTRACT_JSON_PATH, generate, generate_c_header,
    generate_design_tokens_json, generate_rpc_contract_json,
};

#[test]
fn committed_typescript_matches_the_rust_types() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(OUTPUT_PATH);
    let committed = std::fs::read_to_string(&path).expect("the generated file is committed");
    assert!(
        committed == generate(),
        "{OUTPUT_PATH} differs from what the Rust types produce; regenerate it with {REGENERATE_COMMAND}"
    );
}

#[test]
fn committed_native_contracts_match_the_rust_types() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for (rel, generated) in [
        (RPC_CONTRACT_JSON_PATH, generate_rpc_contract_json()),
        (DESIGN_TOKENS_JSON_PATH, generate_design_tokens_json()),
        (C_HEADER_PATH, generate_c_header()),
    ] {
        let committed = std::fs::read_to_string(root.join(rel))
            .unwrap_or_else(|e| panic!("{rel} must be committed ({e})"));
        assert!(
            committed == generated,
            "{rel} differs from what the Rust types produce; regenerate it with {REGENERATE_ALL_COMMAND}"
        );
    }
}

#[test]
fn generation_is_deterministic() {
    assert_eq!(generate(), generate());
    assert_eq!(generate_rpc_contract_json(), generate_rpc_contract_json());
    assert_eq!(generate_design_tokens_json(), generate_design_tokens_json());
    assert_eq!(generate_c_header(), generate_c_header());
}
