//! The committed `web/src/rpc/protocol.generated.ts` is what the Rust types produce.

use std::path::Path;

use brulion_rpc_tsgen::{OUTPUT_PATH, REGENERATE_COMMAND, generate};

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
fn generation_is_deterministic() {
    assert_eq!(generate(), generate());
}
