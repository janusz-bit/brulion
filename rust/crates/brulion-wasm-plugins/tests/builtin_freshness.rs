//! Freshness verification for the committed built-in WASM plugin blobs and `builtin/SOURCE_SHA256`.
//!
//! Ensures that:
//! 1. The real repository's `rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256` matches every
//!    current `plugins/**` input file and every staged `.wasm` blob byte-for-byte, and matches the
//!    canonical formatting emitted by `scripts/build-wasm-plugins.sh`.
//! 2. Any drift or tampering (modified/added/deleted `plugins/` source file, modified `Cargo.lock`,
//!    tampered `.wasm` blob, or malformed/tampered `SOURCE_SHA256`) fails verification cleanly.
//! 3. The committed `.wasm` blobs hold no builder's absolute path (a home folder, a `CARGO_HOME`
//!    registry, a temporary folder): `scripts/build-wasm-plugins.sh` remaps them so the blobs are
//!    the same on every machine (`tests/scripts/tst_build_wasm_plugins.sh` checks the rebuild).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_wasm_plugins::source_hash::{
    BUILTIN_WASM_OUTPUTS, MANIFEST_HEADER, MANIFEST_REL_PATH, SourceManifest,
    collect_expected_hashes, format_manifest, parse_manifest, verify_repo_manifest,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("resolve repository root from CARGO_MANIFEST_DIR")
}

struct TempRepo {
    path: PathBuf,
}

impl TempRepo {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-wasm-freshness-{label}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp repo root");
        Self { path }
    }

    fn write_file(&self, rel_path: &str, bytes: &[u8]) {
        let full = self.path.join(rel_path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).expect("create parent dirs");
        }
        fs::write(&full, bytes).expect("write temp file");
    }

    fn remove_file(&self, rel_path: &str) {
        fs::remove_file(self.path.join(rel_path)).expect("remove temp file");
    }

    fn root(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn seed_valid_temp_repo(label: &str) -> TempRepo {
    let repo = TempRepo::new(label);
    repo.write_file(
        "plugins/Cargo.toml",
        b"[workspace]\nmembers = [\"nawyki\"]\n",
    );
    repo.write_file("plugins/Cargo.lock", b"version = 4\n");
    repo.write_file(
        "plugins/rust-toolchain.toml",
        b"[toolchain]\nchannel = \"1.100.0\"\n",
    );
    repo.write_file(
        "plugins/nawyki/Cargo.toml",
        b"[package]\nname = \"nawyki\"\n",
    );
    repo.write_file(
        "plugins/nawyki/src/lib.rs",
        b"pub fn hello() -> i32 { 1 }\n",
    );
    for &wasm_rel in BUILTIN_WASM_OUTPUTS {
        repo.write_file(wasm_rel, format!("\0asm-stub-{wasm_rel}").as_bytes());
    }
    let hashes = collect_expected_hashes(repo.root()).expect("collect seeded hashes");
    let manifest = format_manifest(&hashes);
    repo.write_file(MANIFEST_REL_PATH, manifest.as_bytes());
    repo
}

#[test]
fn builtin_wasm_blobs_match_source_sha256_manifest() {
    let root = repo_root();
    if let Err(problems) = verify_repo_manifest(&root) {
        panic!(
            "Built-in WASM plugin blobs are out of sync with `plugins/` or `{MANIFEST_REL_PATH}`.\n\
             Run `./scripts/build-wasm-plugins.sh` (inside `nix develop`) and commit the updated blobs + manifest.\n\
             Problems:\n  - {}",
            problems.join("\n  - ")
        );
    }

    // Also assert canonical formatting agrees byte-for-byte with `scripts/build-wasm-plugins.sh`.
    let actual = collect_expected_hashes(&root).expect("collect actual hashes");
    let expected_text = format_manifest(&actual);
    let disk_text =
        fs::read_to_string(root.join(MANIFEST_REL_PATH)).expect("read committed manifest");
    assert_eq!(
        disk_text, expected_text,
        "{MANIFEST_REL_PATH} does not match canonical output; regenerate with `./scripts/build-wasm-plugins.sh`"
    );

    // Sanity check that key inputs and all 7 .wasm outputs are covered.
    assert!(actual.contains_key("plugins/Cargo.toml"));
    assert!(actual.contains_key("plugins/Cargo.lock"));
    assert!(actual.contains_key("plugins/rust-toolchain.toml"));
    assert!(actual.contains_key("plugins/nawyki/src/lib.rs"));
    assert!(actual.contains_key("plugins/silownia/src/lib.rs"));
    assert!(actual.contains_key("plugins/fiszki/src/lib.rs"));
    assert!(actual.contains_key("plugins/asystent/src/lib.rs"));
    assert!(actual.contains_key("plugins/brulion-plugin-sdk/src/lib.rs"));
    assert!(actual.contains_key("plugins/example-hello/src/lib.rs"));
    assert!(actual.contains_key("plugins/e2e-smoke/src/lib.rs"));
    assert!(actual.contains_key("plugins/e2e-hooks/src/lib.rs"));
    for &wasm_rel in BUILTIN_WASM_OUTPUTS {
        assert!(
            actual.contains_key(wasm_rel),
            "manifest must cover {wasm_rel}"
        );
    }
}

/// Byte strings that only a builder's machine puts into a binary: a panic location under a home
/// folder, an unmapped `CARGO_HOME` registry or a temporary folder. The remapped ones read
/// `/cargo/registry/...` and the standard library's `/rustc/<commit>/...`.
const BUILDER_PATH_MARKERS: &[&[u8]] = &[
    b"/home/",
    b"/Users/",
    b"\\Users\\",
    b"/root/",
    b"/.cargo/",
    b"/.rustup/",
    b"/tmp/",
    b"/nix/store/",
];

fn builder_paths_in(bytes: &[u8]) -> Vec<String> {
    BUILDER_PATH_MARKERS
        .iter()
        .filter(|marker| bytes.windows(marker.len()).any(|window| window == **marker))
        .map(|marker| String::from_utf8_lossy(marker).into_owned())
        .collect()
}

#[test]
fn builtin_wasm_blobs_hold_no_builder_paths() {
    let root = repo_root();
    let mut problems = Vec::new();
    for &wasm_rel in BUILTIN_WASM_OUTPUTS {
        let bytes = fs::read(root.join(wasm_rel)).expect("read committed .wasm blob");
        let found = builder_paths_in(&bytes);
        if !found.is_empty() {
            problems.push(format!("{wasm_rel} holds {}", found.join(", ")));
        }
    }
    assert!(
        problems.is_empty(),
        "Built-in WASM plugin blobs hold a builder's absolute path, so they differ per machine.\n\
         Rebuild them with `./scripts/build-wasm-plugins.sh` (inside `nix develop`), which remaps those paths.\n\
         Problems:\n  - {}",
        problems.join("\n  - ")
    );
}

#[test]
fn builder_path_markers_catch_unmapped_paths_only() {
    let leaked = "\0panicked at /home/zażółć/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/serde_json-1.0.157/src/de.rs".as_bytes();
    assert_eq!(builder_paths_in(leaked), ["/home/", "/.cargo/"]);
    assert_eq!(
        builder_paths_in("C:\\Users\\gęś\\.cargo\\registry".as_bytes()),
        ["\\Users\\"]
    );
    assert_eq!(
        builder_paths_in(b"/tmp/nix-shell.x/one/brulion/plugins"),
        ["/tmp/"]
    );
    let remapped = b"/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/serde_json-1.0.157/src/de.rs\0\
        /rustc/0ef1bc386059596dada8fb65b50425aab2ea637a/library/alloc/src/fmt.rs\0nawyki/src/lib.rs";
    assert!(builder_paths_in(remapped).is_empty());
}

#[test]
fn verify_passes_for_clean_tree_and_ignores_target_and_dotfiles() {
    let repo = seed_valid_temp_repo("clean");
    // Build artifacts and dotfiles under plugins/ must not break verification.
    repo.write_file(
        "plugins/target/wasm32-unknown-unknown/release/nawyki.wasm",
        b"build artifact",
    );
    repo.write_file("plugins/nawyki/target/debug/junk", b"nested target");
    repo.write_file("plugins/.gitignore", b"/target/\n");
    repo.write_file("plugins/.DS_Store", b"macos finder junk");
    repo.write_file("plugins/.git/HEAD", b"ref: refs/heads/main\n");

    assert_eq!(verify_repo_manifest(repo.root()), Ok(()));

    // `.cargo/` configuration DOES affect compilation, so adding a file there must be detected.
    repo.write_file("plugins/.cargo/config.toml", b"[build]\njobs = 1\n");
    let errs = verify_repo_manifest(repo.root()).expect_err(".cargo/config.toml must be tracked");
    assert!(
        errs.iter()
            .any(|e| e.contains("missing from manifest: plugins/.cargo/config.toml")),
        "unexpected errors: {errs:?}"
    );
}

#[test]
fn verify_fails_when_plugin_source_file_is_modified() {
    let repo = seed_valid_temp_repo("mod-src");
    repo.write_file(
        "plugins/nawyki/src/lib.rs",
        b"pub fn hello() -> i32 { 2 }\n",
    );

    let errs = verify_repo_manifest(repo.root()).expect_err("modified source must fail");
    assert!(
        errs.iter()
            .any(|e| e.contains("hash mismatch for plugins/nawyki/src/lib.rs")),
        "unexpected errors: {errs:?}"
    );
}

#[test]
fn verify_fails_when_plugins_cargo_lock_changes() {
    let repo = seed_valid_temp_repo("mod-lock");
    repo.write_file("plugins/Cargo.lock", b"version = 4\n# changed\n");

    let errs = verify_repo_manifest(repo.root()).expect_err("modified Cargo.lock must fail");
    assert!(
        errs.iter()
            .any(|e| e.contains("hash mismatch for plugins/Cargo.lock")),
        "unexpected errors: {errs:?}"
    );
}

#[test]
fn verify_fails_when_new_plugin_source_file_is_added_or_deleted() {
    let repo = seed_valid_temp_repo("add-del");
    repo.write_file("plugins/nawyki/src/extra.rs", b"pub const X: u8 = 7;\n");

    let errs = verify_repo_manifest(repo.root()).expect_err("added source file must fail");
    assert!(
        errs.iter()
            .any(|e| e.contains("missing from manifest: plugins/nawyki/src/extra.rs")),
        "unexpected errors: {errs:?}"
    );

    repo.remove_file("plugins/nawyki/src/extra.rs");
    assert_eq!(verify_repo_manifest(repo.root()), Ok(()));

    repo.remove_file("plugins/nawyki/src/lib.rs");
    let errs = verify_repo_manifest(repo.root()).expect_err("deleted source file must fail");
    assert!(
        errs.iter()
            .any(|e| e.contains("stale manifest entry") && e.contains("plugins/nawyki/src/lib.rs")),
        "unexpected errors: {errs:?}"
    );
}

#[test]
fn verify_fails_when_builtin_wasm_or_fixture_blob_is_tampered() {
    let repo = seed_valid_temp_repo("tamper-wasm");
    repo.write_file(
        "rust/crates/brulion-wasm-plugins/builtin/nawyki.wasm",
        b"\0asm-tampered",
    );
    let errs = verify_repo_manifest(repo.root()).expect_err("tampered builtin wasm must fail");
    assert!(
        errs.iter().any(|e| {
            e.contains("hash mismatch for rust/crates/brulion-wasm-plugins/builtin/nawyki.wasm")
        }),
        "unexpected errors: {errs:?}"
    );

    let repo_fixture = seed_valid_temp_repo("tamper-fixture");
    repo_fixture.write_file(
        "rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm",
        b"\0asm-tampered-fixture",
    );
    let errs =
        verify_repo_manifest(repo_fixture.root()).expect_err("tampered example_hello must fail");
    assert!(
        errs.iter().any(|e| {
            e.contains(
                "hash mismatch for rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm",
            )
        }),
        "unexpected errors: {errs:?}"
    );
}

#[test]
fn verify_fails_when_manifest_is_missing_or_tampered() {
    let repo = seed_valid_temp_repo("tamper-manifest");

    // Flip one hex character in the manifest.
    let orig = fs::read_to_string(repo.root().join(MANIFEST_REL_PATH)).unwrap();
    let mut lines: Vec<String> = orig.lines().map(ToString::to_string).collect();
    for line in &mut lines {
        if line.ends_with("  plugins/Cargo.toml") {
            let flipped = if line.starts_with('0') { '1' } else { '0' };
            line.replace_range(0..1, &flipped.to_string());
        }
    }
    repo.write_file(
        MANIFEST_REL_PATH,
        format!("{}\n", lines.join("\n")).as_bytes(),
    );
    let errs = verify_repo_manifest(repo.root()).expect_err("tampered manifest hash must fail");
    assert!(
        errs.iter()
            .any(|e| e.contains("hash mismatch for plugins/Cargo.toml")),
        "unexpected errors: {errs:?}"
    );

    // Missing manifest must fail cleanly.
    repo.remove_file(MANIFEST_REL_PATH);
    let errs = verify_repo_manifest(repo.root()).expect_err("missing manifest must fail");
    assert!(
        errs.iter().any(|e| e.contains("failed to read")),
        "unexpected errors: {errs:?}"
    );
}

#[test]
fn parse_manifest_rejects_malformed_unsorted_duplicate_and_crlf_inputs() {
    let a_hash = "a".repeat(64);
    let b_hash = "b".repeat(64);

    // Valid canonical manifest
    let valid =
        format!("{MANIFEST_HEADER}{a_hash}  plugins/Cargo.lock\n{b_hash}  plugins/Cargo.toml\n");
    let parsed: SourceManifest = parse_manifest(&valid).expect("valid manifest");
    assert_eq!(parsed.entries.len(), 2);

    // Empty / comment-only
    assert!(parse_manifest("# only comments\n\n").is_err());

    // CRLF
    let crlf = format!("{a_hash}  plugins/Cargo.toml\r\n");
    assert!(parse_manifest(&crlf).is_err());

    // Uppercase hex
    let upper = format!("{}  plugins/Cargo.toml\n", "A".repeat(64));
    assert!(parse_manifest(&upper).is_err());

    // Single space separator
    let single_space = format!("{a_hash} plugins/Cargo.toml\n");
    assert!(parse_manifest(&single_space).is_err());

    // Unsorted entries
    let unsorted = format!("{b_hash}  plugins/Cargo.toml\n{a_hash}  plugins/Cargo.lock\n");
    assert!(parse_manifest(&unsorted).is_err());

    // Duplicate entry
    let dup = format!("{a_hash}  plugins/Cargo.toml\n{b_hash}  plugins/Cargo.toml\n");
    assert!(parse_manifest(&dup).is_err());

    // Path traversal / Windows backslash
    let traversal = format!("{a_hash}  plugins/../secret\n");
    assert!(parse_manifest(&traversal).is_err());
    let backslash = format!("{a_hash}  plugins\\Cargo.toml\n");
    assert!(parse_manifest(&backslash).is_err());
}
